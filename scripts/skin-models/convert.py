# Đổi mô hình AI làm da của ModelScope (damo/cv_unet_skin-retouching, Alibaba DAMO) sang ONNX
# để app chạy bằng CPU. Chạy trong GitHub Actions (skin-models.yml), vì máy dev không tải được
# từ modelscope.cn. Chỉ ghi file mô hình khi giấy phép trên trang mô hình là Apache-2.0 hoặc MIT.
#
# Ba mạng:
#   skin_det   tìm mụn, nốt ruồi, vết thâm (768 x 768, ra logit 1 kênh)
#   skin_fill  vẽ lại các vết đó (mảnh 576 x 576 = 512 + 2 x 32 lề, ảnh đã nhân mặt nạ + mặt nạ)
#   skin_gen   lớp "dodge & burn" (soft light) cho cả khuôn mặt ở 512 x 512, ra 3 kênh 0..1
import hashlib
import json
import os
import sys
import time
import urllib.request

import cv2
import numpy as np
import torch
import torch.nn.functional as F

sys.path.insert(0, os.path.dirname(__file__))
from arch import DetectionUNet, RetouchingNet, UNet  # noqa: E402

MID = 'damo/cv_unet_skin-retouching'
ENDPOINTS = ['https://modelscope.cn', 'https://www.modelscope.cn', 'https://modelscope.ai']
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
OUT = os.path.join(ROOT, 'models')
REF = os.path.join(ROOT, 'scripts', 'skin-models', 'out')
TMP = '/tmp/skin-w'
PART = 90 * 1024 * 1024
os.makedirs(REF, exist_ok=True)
os.makedirs(TMP, exist_ok=True)
report = {'started': time.strftime('%Y-%m-%d %H:%M:%S'), 'torch': torch.__version__}


def save_report():
    with open(os.path.join(REF, 'report.json'), 'w') as f:
        json.dump(report, f, indent=2, ensure_ascii=False)


def fetch(path, dst=None):
    errs = []
    for ep in ENDPOINTS:
        url = f'{ep}/api/v1/models/{MID}/repo?Revision=master&FilePath={path}'
        try:
            req = urllib.request.Request(url, headers={'User-Agent': 'rawpick-convert/1'})
            with urllib.request.urlopen(req, timeout=900) as r:
                data = r.read()
            if data[:1] == b'{' and len(data) < 4096 and b'"Code"' in data:
                raise RuntimeError(data[:300].decode('utf8', 'replace'))
            if dst:
                with open(dst, 'wb') as f:
                    f.write(data)
            report.setdefault('fetched', {})[path] = {'from': ep, 'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
            return data
        except Exception as e:  # try the next endpoint
            errs.append(f'{ep}: {e}')
    raise RuntimeError(f'{path}: ' + ' | '.join(errs))


def list_files():
    for ep in ENDPOINTS:
        url = f'{ep}/api/v1/models/{MID}/repo/files?Revision=master&Recursive=True'
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers={'User-Agent': 'rawpick-convert/1'}), timeout=60) as r:
                j = json.loads(r.read())
            return [(f.get('Path'), f.get('Size')) for f in j.get('Data', {}).get('Files', [])]
        except Exception as e:
            report.setdefault('list_errors', []).append(f'{ep}: {e}')
    return []


def load_ckpt(p):
    try:
        return torch.load(p, map_location='cpu', weights_only=True)
    except Exception:
        return torch.load(p, map_location='cpu', weights_only=False)


def export(model, args, name, inputs, outputs):
    path = os.path.join(TMP, name + '.onnx')
    with torch.no_grad():
        torch.onnx.export(model, args, path, opset_version=13, input_names=inputs, output_names=outputs, do_constant_folding=True)
    import onnx
    import onnxruntime as ort
    m = onnx.load(path)
    onnx.checker.check_model(m)
    sess = ort.InferenceSession(path, providers=['CPUExecutionProvider'])
    feeds = {n: a.numpy() for n, a in zip(inputs, args if isinstance(args, tuple) else (args,))}
    got = sess.run(None, feeds)[0]
    with torch.no_grad():
        want = model(*args) if isinstance(args, tuple) else model(args)
    diff = float(np.abs(got - want.numpy()).max())
    size = os.path.getsize(path)
    report.setdefault('onnx', {})[name] = {'bytes': size, 'max_abs_diff_vs_torch': diff, 'ops': sorted({n.op_type for n in m.graph.node})}
    return path, feeds


def slim(path, feeds, name):
    """Fold the constant shape arithmetic, then keep the weights as float16 with a Cast back to
    float32 in front of each: half the size, and the app still computes in float32."""
    import onnx
    import onnxruntime as ort
    from onnx import TensorProto, helper, numpy_helper
    folded = os.path.join(TMP, name + '.folded.onnx')
    so = ort.SessionOptions()
    so.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
    so.optimized_model_filepath = folded
    ort.InferenceSession(path, so, providers=['CPUExecutionProvider'])
    m = onnx.load(folded)
    g = m.graph
    casts, halves = [], []
    for init in list(g.initializer):
        a = numpy_helper.to_array(init)
        if init.data_type == TensorProto.FLOAT and a.size >= 1024:
            h = numpy_helper.from_array(a.astype(np.float16), init.name + '_f16')
            halves.append(h)
            casts.append(helper.make_node('Cast', [h.name], [init.name], to=TensorProto.FLOAT, name=init.name + '_to_f32'))
            g.initializer.remove(init)
    g.initializer.extend(halves)
    nodes = list(g.node)
    del g.node[:]
    g.node.extend(casts + nodes)
    out = os.path.join(TMP, name + '.slim.onnx')
    onnx.save(m, out)
    onnx.checker.check_model(out)
    a = ort.InferenceSession(path, providers=['CPUExecutionProvider']).run(None, feeds)[0]
    b = ort.InferenceSession(out, providers=['CPUExecutionProvider']).run(None, feeds)[0]
    report['onnx'][name].update({'slim_bytes': os.path.getsize(out), 'slim_max_abs_diff': float(np.abs(a - b).max()), 'slim_ops': sorted({n.op_type for n in m.graph.node})})
    return out


def place(path, name):
    """Copy into models/, split in 90 MB parts when too big for git (name.onnx.000, .001, ...)."""
    data = open(path, 'rb').read()
    for old in os.listdir(OUT):
        if old.startswith(name + '.onnx'):
            os.remove(os.path.join(OUT, old))
    if len(data) <= PART:
        open(os.path.join(OUT, name + '.onnx'), 'wb').write(data)
        parts = 1
    else:
        parts = 0
        for i in range(0, len(data), PART):
            open(os.path.join(OUT, f'{name}.onnx.{parts:03d}'), 'wb').write(data[i:i + PART])
            parts += 1
    report.setdefault('placed', {})[name] = {'parts': parts, 'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data)}


# ------------------------------------------------------------------ reference run (same steps as
# modelscope/pipelines/cv/skin_retouching_pipeline.py, but with a given face box)

def gen_diffuse_mask(size=500, w=20):
    a = np.ones((size, size), np.float32)
    for i in range(size):
        for j in range(size):
            if w <= i <= size - w and w <= j <= size - w:
                v = 1.0
            elif i <= w:
                v = i / w
            elif i > size - w:
                v = (size - i) / w
            else:
                v = 1.0
            if j <= w:
                v = min(v, j / w)
            elif j > size - w:
                v = min(v, (size - j) / w)
            a[i, j] = v
    return torch.from_numpy(np.dstack([a] * 3)).permute(2, 0, 1)[None]


def reference(img_rgb, box, det, fill, gen, tag):
    x, y, w, h = box
    L = int(1.5 * max(w, h))
    cx, cy = x + w / 2, y + h / 2
    x1, x2, y1, y2 = int(cx - L / 2), int(cx + L / 2), int(cy - L / 2), int(cy + L / 2)
    t, b, l, r = max(y1, 0), min(y2, img_rgb.shape[0]), max(x1, 0), min(x2, img_rgb.shape[1])
    roi = torch.from_numpy(img_rgb[t:b, l:r].transpose(2, 0, 1).copy())[None].float() / 255.0
    roi = (roi - 0.5) * 2
    H, W = roi.shape[2:]
    with torch.no_grad():
        m = torch.sigmoid(det(F.interpolate(roi, size=(768, 768), mode='bilinear', align_corners=True)))
        m = F.interpolate(m, size=(H, W), mode='nearest')
        lo, hi = (m >= 0.35).float(), (m >= 0.5).float()
        m = (m * (1 - hi) + hi) * lo
        keep = 1 - m
        P = 512
        Hs, Ws = (H + P - 1) // P * P, (W + P - 1) // P * P
        ip = F.pad(roi, (0, Ws - W, 0, Hs - H), value=0)
        mp = F.pad(keep, (0, Ws - W, 0, Hs - H), value=0)
        ip = F.pad(ip, (32, 32, 32, 32), value=0)
        mp = F.pad(mp, (32, 32, 32, 32), value=0)
        comp = torch.zeros_like(ip)
        for i in range(Hs // P):
            for j in range(Ws // P):
                a = ip[:, :, P * i:P * (i + 1) + 64, P * j:P * (j + 1) + 64]
                k = mp[:, :, P * i:P * (i + 1) + 64, P * j:P * (j + 1) + 64]
                o = fill(a * k, k)
                c = a * k + (1 - k) * o
                comp[:, :, P * i + 32:P * (i + 1) + 32, P * j + 32:P * (j + 1) + 32] = c[:, :, 32:-32, 32:-32]
        local = comp[:, :, 32:32 + H, 32:32 + W]
        mg = gen(F.interpolate(local, (512, 512), mode='bilinear'))
        mg = F.interpolate(mg, (H, W), mode='bilinear')[0].permute(1, 2, 0)
        dm = F.interpolate(gen_diffuse_mask(), (H, W), mode='bilinear')[0].permute(1, 2, 0)
        mg = (mg - 0.5) * dm + 0.5
        im = (local[0].permute(1, 2, 0) + 1) / 2
        pred = (1 - 2 * mg) * im * im + 2 * mg * im
    out = img_rgb.copy()
    out[t:b, l:r] = (pred.clamp(0, 1) * 255).byte().numpy()
    loc = img_rgb.copy()
    loc[t:b, l:r] = (((local[0].permute(1, 2, 0) + 1) / 2).clamp(0, 1) * 255).byte().numpy()
    cv2.imwrite(os.path.join(REF, f'{tag}_out.png'), out[:, :, ::-1])
    cv2.imwrite(os.path.join(REF, f'{tag}_local.png'), loc[:, :, ::-1])
    cv2.imwrite(os.path.join(REF, f'{tag}_mask.png'), (m[0, 0].numpy() * 255).astype(np.uint8))
    cv2.imwrite(os.path.join(REF, f'{tag}_mg.png'), (mg.clamp(0, 1).numpy()[:, :, ::-1] * 255).astype(np.uint8))
    report.setdefault('reference', {})[tag] = {'roi': [l, t, r - l, b - t], 'blemish_px': int((m > 0).sum()), 'mg_mean': [float(v) for v in mg.reshape(-1, 3).mean(0)], 'mg_sd': [float(v) for v in mg.reshape(-1, 3).std(0)]}


def main():
    try:
        report['files'] = list_files()
        readme = fetch('README.md').decode('utf8', 'replace')
        open(os.path.join(REF, 'README-modelscope.md'), 'w').write(readme)
        lic = [l.strip() for l in readme.splitlines()[:60] if l.lower().strip().startswith('license')]
        report['license'] = lic
        try:
            report['configuration'] = json.loads(fetch('configuration.json'))
        except Exception as e:
            report['configuration_error'] = str(e)
        ok = any(('apache' in l.lower()) or ('mit' in l.lower().split()) for l in lic)
        report['license_ok'] = ok
        fetch('pytorch_model.pt', os.path.join(TMP, 'pytorch_model.pt'))
        fetch('joint_20210926.pth', os.path.join(TMP, 'joint_20210926.pth'))
        gen = UNet(3, 3, init_weights=False)
        gen.load_state_dict(load_ckpt(os.path.join(TMP, 'pytorch_model.pt'))['generator'])
        ck = load_ckpt(os.path.join(TMP, 'joint_20210926.pth'))
        fill = RetouchingNet(in_channels=4, out_channels=3, init_weights=False)
        fill.load_state_dict(ck['inpainting_net'])
        det = DetectionUNet(n_channels=3, n_classes=1, init_weights=False)
        det.load_state_dict(ck['detection_net'])
        for m in (gen, fill, det):
            m.eval()
        torch.manual_seed(0)
        pg = slim(*export(gen, torch.rand(1, 3, 512, 512) * 2 - 1, 'skin_gen', ['image'], ['mg']), 'skin_gen')
        pd = slim(*export(det, torch.rand(1, 3, 768, 768) * 2 - 1, 'skin_det', ['image'], ['logits']), 'skin_det')
        img = cv2.imread(os.path.join(ROOT, 'core', 'tests', 'data', 'chan-dung.jpg'))[:, :, ::-1].copy()
        H, W = img.shape[:2]
        reference(img, (0.349 * W, 0.124 * H, 0.178 * W, 0.217 * H), det, fill, gen, 'chan-dung')
        # The inpainting net (144 MB) is only used for the reference run: the app fills the
        # found spots with MI-GAN, which it already ships.
        if ok:
            for p, n in ((pg, 'skin_gen'), (pd, 'skin_det')):
                place(p, n)
        report['done'] = True
    except Exception as e:
        import traceback
        report['error'] = traceback.format_exc()
    save_report()
    print(json.dumps(report, indent=2, ensure_ascii=False)[:20000])


if __name__ == '__main__':
    main()
