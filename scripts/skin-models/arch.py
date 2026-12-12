# Model architectures of ModelScope's portrait skin retouching (damo/cv_unet_skin-retouching),
# copied from modelscope/models/cv/skin_retouching (Copyright (c) Alibaba, Inc. and its
# affiliates, Apache License 2.0), unchanged apart from being gathered into one file.
import warnings

import torch
import torch.nn as nn
import torch.nn.functional as F

warnings.filterwarnings(action='ignore')



def weights_init(init_type='kaiming', gain=0.02):

    def init_func(m):
        classname = m.__class__.__name__
        if hasattr(m, 'weight') and (classname.find('Conv') != -1
                                     or classname.find('Linear') != -1):

            if init_type == 'normal':
                nn.init.normal_(m.weight.data, 0.0, gain)
            elif init_type == 'xavier':
                nn.init.xavier_normal_(m.weight.data, gain=gain)
            elif init_type == 'kaiming':
                nn.init.kaiming_normal_(m.weight.data, a=0, mode='fan_in')
            elif init_type == 'orthogonal':
                nn.init.orthogonal_(m.weight.data, gain=gain)

            if hasattr(m, 'bias') and m.bias is not None:
                nn.init.constant_(m.bias.data, 0.0)

        elif classname.find('BatchNorm2d') != -1:
            nn.init.normal_(m.weight.data, 1.0, gain)
            nn.init.constant_(m.bias.data, 0.0)

    return init_func


def spectral_norm(module, mode=True):

    if mode:
        return nn.utils.spectral_norm(module)

    return module






class double_conv(nn.Module):
    '''(conv => BN => ReLU) * 2'''

    def __init__(self, in_ch, out_ch):
        super(double_conv, self).__init__()
        self.conv = nn.Sequential(
            nn.Conv2d(in_ch, out_ch, 3, padding=1), nn.BatchNorm2d(out_ch),
            nn.ReLU(inplace=True), nn.Conv2d(out_ch, out_ch, 3, padding=1),
            nn.BatchNorm2d(out_ch), nn.ReLU(inplace=True))

    def forward(self, x):
        x = self.conv(x)
        return x


class inconv(nn.Module):

    def __init__(self, in_ch, out_ch):
        super(inconv, self).__init__()
        self.conv = double_conv(in_ch, out_ch)

    def forward(self, x):
        x = self.conv(x)
        return x


class down(nn.Module):

    def __init__(self, in_ch, out_ch):
        super(down, self).__init__()
        self.mpconv = nn.Sequential(
            nn.MaxPool2d(2), double_conv(in_ch, out_ch))

    def forward(self, x):
        x = self.mpconv(x)
        return x


class up(nn.Module):

    def __init__(self, in_ch, out_ch, bilinear=True):
        super(up, self).__init__()

        if bilinear:
            self.up = nn.Upsample(
                scale_factor=2, mode='bilinear', align_corners=True)
        else:
            self.up = nn.ConvTranspose2d(in_ch // 2, in_ch // 2, 2, stride=2)

        self.conv = double_conv(in_ch, out_ch)

    def forward(self, x1, x2):
        x1 = self.up(x1)

        diffY = x2.size()[2] - x1.size()[2]
        diffX = x2.size()[3] - x1.size()[3]

        x1 = F.pad(
            x1,
            (diffX // 2, diffX - diffX // 2, diffY // 2, diffY - diffY // 2))

        x = torch.cat([x2, x1], dim=1)
        x = self.conv(x)
        return x


class outconv(nn.Module):

    def __init__(self, in_ch, out_ch):
        super(outconv, self).__init__()
        self.conv = nn.Conv2d(in_ch, out_ch, 1)

    def forward(self, x):
        x = self.conv(x)
        return x


class UNet(nn.Module):

    def __init__(self,
                 n_channels,
                 n_classes,
                 deep_supervision=False,
                 init_weights=True):
        super(UNet, self).__init__()
        self.deep_supervision = deep_supervision
        self.inc = inconv(n_channels, 64)
        self.down1 = down(64, 128)
        self.down2 = down(128, 256)
        self.down3 = down(256, 512)
        self.down4 = down(512, 512)
        self.up1 = up(1024, 256)
        self.up2 = up(512, 128)
        self.up3 = up(256, 64)
        self.up4 = up(128, 64)
        self.outc = outconv(64, n_classes)

        self.dsoutc4 = outconv(256, n_classes)
        self.dsoutc3 = outconv(128, n_classes)
        self.dsoutc2 = outconv(64, n_classes)
        self.dsoutc1 = outconv(64, n_classes)

        self.sigmoid = nn.Sigmoid()

        if init_weights:
            self.apply(weights_init())

    def forward(self, x):
        x1 = self.inc(x)
        x2 = self.down1(x1)
        x3 = self.down2(x2)
        x4 = self.down3(x3)
        x5 = self.down4(x4)
        x44 = self.up1(x5, x4)
        x33 = self.up2(x44, x3)
        x22 = self.up3(x33, x2)
        x11 = self.up4(x22, x1)
        x0 = self.outc(x11)
        x0 = self.sigmoid(x0)
        if self.deep_supervision:
            x11 = F.interpolate(
                self.dsoutc1(x11), x0.shape[2:], mode='bilinear')
            x22 = F.interpolate(
                self.dsoutc2(x22), x0.shape[2:], mode='bilinear')
            x33 = F.interpolate(
                self.dsoutc3(x33), x0.shape[2:], mode='bilinear')
            x44 = F.interpolate(
                self.dsoutc4(x44), x0.shape[2:], mode='bilinear')

            return x0, x11, x22, x33, x44
        else:
            return x0



class ConvBNActiv(nn.Module):

    def __init__(self,
                 in_channels,
                 out_channels,
                 bn=True,
                 sample='none-3',
                 activ='relu',
                 bias=False):
        super(ConvBNActiv, self).__init__()

        if sample == 'down-7':
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=7,
                stride=2,
                padding=3,
                bias=bias)
        elif sample == 'down-5':
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=5,
                stride=2,
                padding=2,
                bias=bias)
        elif sample == 'down-3':
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=3,
                stride=2,
                padding=1,
                bias=bias)
        else:
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=3,
                stride=1,
                padding=1,
                bias=bias)

        if bn:
            self.bn = nn.BatchNorm2d(out_channels)

        if activ == 'relu':
            self.activation = nn.ReLU()
        elif activ == 'leaky':
            self.activation = nn.LeakyReLU(negative_slope=0.2)

    def forward(self, images):

        outputs = self.conv(images)
        if hasattr(self, 'bn'):
            outputs = self.bn(outputs)
        if hasattr(self, 'activation'):
            outputs = self.activation(outputs)

        return outputs




class DetectionUNet(nn.Module):

    def __init__(self,
                 n_channels,
                 n_classes,
                 up_sampling_node='nearest',
                 init_weights=True):
        super(DetectionUNet, self).__init__()

        self.n_classes = n_classes
        self.up_sampling_node = up_sampling_node

        self.ec_images_1 = ConvBNActiv(
            n_channels, 64, bn=False, sample='down-3')
        self.ec_images_2 = ConvBNActiv(64, 128, sample='down-3')
        self.ec_images_3 = ConvBNActiv(128, 256, sample='down-3')
        self.ec_images_4 = ConvBNActiv(256, 512, sample='down-3')
        self.ec_images_5 = ConvBNActiv(512, 512, sample='down-3')
        self.ec_images_6 = ConvBNActiv(512, 512, sample='down-3')

        self.dc_images_6 = ConvBNActiv(512 + 512, 512, activ='leaky')
        self.dc_images_5 = ConvBNActiv(512 + 512, 512, activ='leaky')
        self.dc_images_4 = ConvBNActiv(512 + 256, 256, activ='leaky')
        self.dc_images_3 = ConvBNActiv(256 + 128, 128, activ='leaky')
        self.dc_images_2 = ConvBNActiv(128 + 64, 64, activ='leaky')
        self.dc_images_1 = nn.Conv2d(64 + n_channels, n_classes, kernel_size=1)

        if init_weights:
            self.apply(weights_init())

    def forward(self, input_images):

        ec_images = {}

        ec_images['ec_images_0'] = input_images
        ec_images['ec_images_1'] = self.ec_images_1(input_images)
        ec_images['ec_images_2'] = self.ec_images_2(ec_images['ec_images_1'])
        ec_images['ec_images_3'] = self.ec_images_3(ec_images['ec_images_2'])
        ec_images['ec_images_4'] = self.ec_images_4(ec_images['ec_images_3'])
        ec_images['ec_images_5'] = self.ec_images_5(ec_images['ec_images_4'])
        ec_images['ec_images_6'] = self.ec_images_6(ec_images['ec_images_5'])
        # --------------
        # images decoder
        # --------------
        logits = ec_images['ec_images_6']

        for _ in range(6, 0, -1):

            ec_images_skip = 'ec_images_{:d}'.format(_ - 1)
            dc_conv = 'dc_images_{:d}'.format(_)

            logits = F.interpolate(
                logits, scale_factor=2, mode=self.up_sampling_node)
            logits = torch.cat((logits, ec_images[ec_images_skip]), dim=1)

            logits = getattr(self, dc_conv)(logits)

        return logits



class GatedConvBNActiv(nn.Module):

    def __init__(self,
                 in_channels,
                 out_channels,
                 bn=True,
                 sample='none-3',
                 activ='relu',
                 bias=False):
        super(GatedConvBNActiv, self).__init__()

        if sample == 'down-7':
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=7,
                stride=2,
                padding=3,
                bias=bias)
            self.gate = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=7,
                stride=2,
                padding=3,
                bias=bias)
        elif sample == 'down-5':
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=5,
                stride=2,
                padding=2,
                bias=bias)
            self.gate = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=5,
                stride=2,
                padding=2,
                bias=bias)
        elif sample == 'down-3':
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=3,
                stride=2,
                padding=1,
                bias=bias)
            self.gate = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=3,
                stride=2,
                padding=1,
                bias=bias)
        else:
            self.conv = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=3,
                stride=1,
                padding=1,
                bias=bias)
            self.gate = nn.Conv2d(
                in_channels,
                out_channels,
                kernel_size=3,
                stride=1,
                padding=1,
                bias=bias)

        if bn:
            self.bn = nn.BatchNorm2d(out_channels)

        if activ == 'relu':
            self.activation = nn.ReLU()
        elif activ == 'leaky':
            self.activation = nn.LeakyReLU(negative_slope=0.2)

        self.sigmoid = nn.Sigmoid()

    def forward(self, x):

        images = self.conv(x)
        gates = self.sigmoid(self.gate(x))

        if hasattr(self, 'bn'):
            images = self.bn(images)
        if hasattr(self, 'activation'):
            images = self.activation(images)

        images = images * gates

        return images






class RetouchingNet(nn.Module):

    def __init__(self,
                 in_channels=3,
                 out_channels=3,
                 up_sampling_node='nearest',
                 init_weights=True):
        super(RetouchingNet, self).__init__()

        self.freeze_ec_bn = False
        self.up_sampling_node = up_sampling_node

        self.ec_images_1 = GatedConvBNActiv(
            in_channels, 64, bn=False, sample='down-3')
        self.ec_images_2 = GatedConvBNActiv(64, 128, sample='down-3')
        self.ec_images_3 = GatedConvBNActiv(128, 256, sample='down-3')
        self.ec_images_4 = GatedConvBNActiv(256, 512, sample='down-3')
        self.ec_images_5 = GatedConvBNActiv(512, 512, sample='down-3')
        self.ec_images_6 = GatedConvBNActiv(512, 512, sample='down-3')

        self.dc_images_6 = GatedConvBNActiv(512 + 512, 512, activ='leaky')
        self.dc_images_5 = GatedConvBNActiv(512 + 512, 512, activ='leaky')
        self.dc_images_4 = GatedConvBNActiv(512 + 256, 256, activ='leaky')
        self.dc_images_3 = GatedConvBNActiv(256 + 128, 128, activ='leaky')
        self.dc_images_2 = GatedConvBNActiv(128 + 64, 64, activ='leaky')
        self.dc_images_1 = GatedConvBNActiv(
            64 + in_channels,
            out_channels,
            bn=False,
            sample='none-3',
            activ=None,
            bias=True)

        self.tanh = nn.Tanh()

        if init_weights:
            self.apply(weights_init())

    def forward(self, input_images, input_masks):

        ec_images = {}

        ec_images['ec_images_0'] = torch.cat((input_images, input_masks),
                                             dim=1)
        ec_images['ec_images_1'] = self.ec_images_1(ec_images['ec_images_0'])
        ec_images['ec_images_2'] = self.ec_images_2(ec_images['ec_images_1'])
        ec_images['ec_images_3'] = self.ec_images_3(ec_images['ec_images_2'])

        ec_images['ec_images_4'] = self.ec_images_4(ec_images['ec_images_3'])
        ec_images['ec_images_5'] = self.ec_images_5(ec_images['ec_images_4'])
        ec_images['ec_images_6'] = self.ec_images_6(ec_images['ec_images_5'])

        # --------------
        # images decoder
        # --------------
        dc_images = ec_images['ec_images_6']
        for _ in range(6, 0, -1):
            ec_images_skip = 'ec_images_{:d}'.format(_ - 1)
            dc_conv = 'dc_images_{:d}'.format(_)

            dc_images = F.interpolate(
                dc_images, scale_factor=2, mode=self.up_sampling_node)
            dc_images = torch.cat((dc_images, ec_images[ec_images_skip]),
                                  dim=1)

            dc_images = getattr(self, dc_conv)(dc_images)

        outputs = self.tanh(dc_images)

        return outputs

    def train(self, mode=True):

        super().train(mode)

        if self.freeze_ec_bn:
            for name, module in self.named_modules():
                if isinstance(module, nn.BatchNorm2d):
                    module.eval()
