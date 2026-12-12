# Đổi mô hình CLIP ViT-B/32 (OpenAI, MIT) sang ONNX cho app chạy bằng CPU, kèm:
#   - đầu chấm "đẹp" LAION aesthetic predictor v1 cho ViT-B/32 (LAION-AI, MIT): 512 số + 1;
#   - vector chữ của các câu mô tả cảnh sự kiện (để nhận cảnh không cần chạy phần chữ trong app).
# Chạy trong GitHub Actions (clip-model.yml) vì máy dev không tải được trọng số OpenAI.
# Kết quả:
#   /tmp/clip-out/clip_vit_b32_visual.onnx  (trọng số float16 + Cast, đưa lên GitHub Release)
#   models/clip_vit_b32_extra.json           (đầu LAION, vector chữ, chuẩn hoá ảnh; lưu trong git)
#   scripts/clip-model/out/report.json       (kích thước, sha256, sai khác so với PyTorch, ảnh mẫu)
import hashlib
import json
import os
import sys
import time
import urllib.request

import numpy as np
import torch
from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
REF = os.path.join(ROOT, 'scripts', 'clip-model', 'out')
TMP = '/tmp/clip-w'
DIST = '/tmp/clip-out'
for d in (REF, TMP, DIST):
    os.makedirs(d, exist_ok=True)
report = {'started': time.strftime('%Y-%m-%d %H:%M:%S'), 'torch': torch.__version__}
MEAN = [0.48145466, 0.4578275, 0.40821073]
STD = [0.26862954, 0.26130258, 0.27577711]
SIDE = 224
LAION = 'https://raw.githubusercontent.com/LAION-AI/aesthetic-predictor/main/sa_0_4_vit_b_32_linear.pth'

# Cảnh sự kiện (khoá trùng scene.rs) -> các câu mô tả; vector trung bình của các câu là vector cảnh.
SCENES = {
    'overview': ['a wide shot of a conference hall full of people', 'a wide view of an event venue with a stage and an audience', 'an aerial view of a crowd at an event'],
    'speaker': ['a person speaking into a microphone at a podium', 'a speaker giving a presentation on stage', 'a person holding a microphone and talking'],
    'portrait': ['a close-up portrait photo of a person', 'a head and shoulders portrait of a smiling person'],
    'interaction': ['two people shaking hands', 'a person handing a certificate or award to another person', 'people talking to each other at an event'],
    'group': ['a group photo of people standing in a row posing for the camera', 'a large group of people posing together on a stage'],
    'activity': ['an audience sitting and listening at a conference', 'people working together at tables in a workshop', 'students in a classroom'],
    'detail': ['a close-up of flowers and decorations', 'a banner or backdrop with a logo and text', 'a close-up of documents, a name card or a gift on a table', 'food and drinks on a table'],
    'moment': ['people laughing and cheering', 'an audience clapping', 'a performer singing or dancing on stage'],
}
# Chất lượng chung (dùng làm số đo phụ cho AI học gu).
QUALITY = {
    'pro': ['a professional event photograph, sharp and well composed'],
    'snap': ['a blurry, badly framed amateur snapshot'],
}


def sha(b):
    return hashlib.sha256(b).hexdigest()


def save_report():
    with open(os.path.join(REF, 'report.json'), 'w') as f:
        json.dump(report, f, indent=2, ensure_ascii=False)


def preprocess(img):
    """Như CLIP: cạnh ngắn về 224 (bicubic), cắt giữa 224 x 224, chuẩn hoá."""
    w, h = img.size
    k = SIDE / min(w, h)
    img = img.convert('RGB').resize((max(SIDE, round(w * k)), max(SIDE, round(h * k))), Image.BICUBIC)
    w, h = img.size
    l, t = (w - SIDE) // 2, (h - SIDE) // 2
    a = np.asarray(img.crop((l, t, l + SIDE, t + SIDE)), dtype=np.float32) / 255.0
    a = (a - np.array(MEAN, np.float32)) / np.array(STD, np.float32)
    return torch.from_numpy(a.transpose(2, 0, 1)[None].copy())


def slim(path, out, feeds):
    """Trọng số float16 với một Cast về float32 trước mỗi cái: nửa dung lượng, app vẫn tính float32."""
    import onnx
    import onnxruntime as ort
    from onnx import TensorProto, helper, numpy_helper
    folded = os.path.join(TMP, 'folded.onnx')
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
            hh = numpy_helper.from_array(a.astype(np.float16), init.name + '_f16')
            halves.append(hh)
            casts.append(helper.make_node('Cast', [hh.name], [init.name], to=TensorProto.FLOAT, name=init.name + '_to_f32'))
            g.initializer.remove(init)
    g.initializer.extend(halves)
    nodes = list(g.node)
    del g.node[:]
    g.node.extend(casts + nodes)
    onnx.save(m, out)
    onnx.checker.check_model(out)
    a = ort.InferenceSession(path, providers=['CPUExecutionProvider']).run(None, feeds)[0]
    b = ort.InferenceSession(out, providers=['CPUExecutionProvider']).run(None, feeds)[0]
    cos = float((a * b).sum() / np.linalg.norm(a) / np.linalg.norm(b))
    report['slim'] = {'bytes': os.path.getsize(out), 'cosine_vs_fp32': cos, 'ops': sorted({n.op_type for n in m.graph.node})}
    assert cos > 0.999, cos


def main():
    import open_clip
    # CLIP_WEIGHTS: thử trên máy dev với một file trọng số có sẵn (kiến trúc ViT-B-32-quickgelu).
    local = os.environ.get('CLIP_WEIGHTS')
    model, _, _ = open_clip.create_model_and_transforms('ViT-B-32-quickgelu' if local else 'ViT-B-32', pretrained=local or 'openai')
    model.eval()
    tok = open_clip.get_tokenizer('ViT-B-32')
    report['open_clip'] = open_clip.__version__

    # Ảnh: phần nhìn ra vector 512 (chưa chuẩn hoá).
    x = torch.randn(1, 3, SIDE, SIDE)
    fp32 = os.path.join(TMP, 'visual.onnx')
    torch.onnx.export(model.visual, x, fp32, opset_version=14, input_names=['image'], output_names=['embedding'], dynamo=False)
    out = os.path.join(DIST, 'clip_vit_b32_visual.onnx')
    slim(fp32, out, {'image': x.numpy()})
    data = open(out, 'rb').read()
    report['visual'] = {'file': os.path.basename(out), 'bytes': len(data), 'sha256': sha(data)}

    # Đầu chấm đẹp LAION (Linear 512 -> 1 trên vector đã chuẩn hoá).
    req = urllib.request.Request(LAION, headers={'User-Agent': 'rawpick-convert/1'})
    raw = urllib.request.urlopen(req, timeout=300).read()
    report['laion'] = {'url': LAION, 'bytes': len(raw), 'sha256': sha(raw)}
    p = os.path.join(TMP, 'laion.pth')
    open(p, 'wb').write(raw)
    sd = torch.load(p, map_location='cpu')
    report['laion']['keys'] = {k: list(v.shape) for k, v in sd.items()}
    wk = [k for k in sd if k.endswith('weight')][0]
    bk = [k for k in sd if k.endswith('bias')][0]
    head_w, head_b = sd[wk].reshape(-1).float(), float(sd[bk].reshape(-1)[0])
    assert head_w.numel() == 512

    # Chữ: vector cảnh và vector chất lượng (chuẩn hoá, trung bình các câu, chuẩn hoá lại).
    def text_vec(lines):
        with torch.no_grad():
            t = model.encode_text(tok(lines)).float()
        t = t / t.norm(dim=-1, keepdim=True)
        m = t.mean(0)
        return (m / m.norm()).tolist()

    scenes = {k: [round(v, 6) for v in text_vec(v)] for k, v in SCENES.items()}
    quality = {k: [round(v, 6) for v in text_vec(v)] for k, v in QUALITY.items()}
    extra = {
        'model': 'CLIP ViT-B/32 (OpenAI), open_clip ' + open_clip.__version__,
        'side': SIDE, 'mean': MEAN, 'std': STD,
        'logit_scale': float(model.logit_scale.exp()),
        'aesthetic': {'source': LAION, 'weight': [round(v, 7) for v in head_w.tolist()], 'bias': head_b},
        'scenes': scenes, 'scene_prompts': SCENES,
        'quality': quality, 'quality_prompts': QUALITY,
    }
    with open(os.path.join(ROOT, 'models', 'clip_vit_b32_extra.json'), 'w') as f:
        json.dump(extra, f, ensure_ascii=False)

    # Ảnh mẫu: để kiểm thử trong Rust so cùng con số.
    import onnxruntime as ort
    sess = ort.InferenceSession(out, providers=['CPUExecutionProvider'])
    refs = {}
    for name in sorted(os.listdir(os.path.join(ROOT, 'core', 'tests', 'data'))):
        if not name.lower().endswith('.jpg'):
            continue
        img = Image.open(os.path.join(ROOT, 'core', 'tests', 'data', name))
        e = sess.run(None, {'image': preprocess(img).numpy()})[0][0]
        e = e / np.linalg.norm(e)
        aes = float(np.dot(e, head_w.numpy()) + head_b)
        sims = {k: float(np.dot(e, np.array(v))) for k, v in scenes.items()}
        refs[name] = {'aesthetic': aes, 'scene_sims': sims, 'embedding_head': [round(float(v), 5) for v in e[:16]]}
    report['samples'] = refs
    report['finished'] = time.strftime('%Y-%m-%d %H:%M:%S')
    save_report()
    print(json.dumps(report, indent=1, ensure_ascii=False)[:4000])


if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        report['error'] = repr(e)
        save_report()
        raise
