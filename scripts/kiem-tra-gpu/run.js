// So bản xem trước GPU (app/ui/gpu.js) với phép chỉnh màu của CPU (core/src/develop.rs, rawdev.rs)
// trên từng thanh chỉnh của scen.json. Chạy sau mỗi lần sửa develop.rs hoặc gpu.js:
//   cargo build --release -p rawpick-core --example gpu_ref
//   node scripts/kiem-tra-gpu/run.js <ảnh RAW hoặc JPG>...
// Cần Node + Playwright (Chromium). Không có card đồ hoạ thì dùng SwiftShader (chậm nhưng đúng).
// Đạt khi mọi kiểu chỉnh lệch trung bình <= 0.05/255 và 99% điểm ảnh lệch <= 1.
const { chromium } = require('playwright');
const { execFileSync } = require('child_process');
const http = require('http');
const fs = require('fs');
const os = require('os');
const path = require('path');

const ROOT = path.resolve(__dirname, '../..');
const REF = path.join(ROOT, 'target/release/examples/gpu_ref' + (process.platform === 'win32' ? '.exe' : ''));
const SCEN = JSON.parse(fs.readFileSync(path.join(__dirname, 'scen.json')));
const DEV0 = { temp: 0, tint: 0, exposure: 0, contrast: 0, highlights: 0, shadows: 0, whites: 0, blacks: 0, texture: 0, clarity: 0, dehaze: 0, vibrance: 0, saturation: 0, curve: [], curveR: [], curveG: [], curveB: [], hue: [0, 0, 0, 0, 0, 0, 0, 0], sat: [0, 0, 0, 0, 0, 0, 0, 0], lum: [0, 0, 0, 0, 0, 0, 0, 0], gradeShadows: [0, 0, 0], gradeMids: [0, 0, 0], gradeHighs: [0, 0, 0], gradeGlobal: [0, 0, 0], gradeBlending: 50, gradeBalance: 0, sharpen: 0, vignette: 0, grain: 0 };

const photos = process.argv.slice(2);
if (!photos.length) { console.error('node scripts/kiem-tra-gpu/run.js <ảnh>...'); process.exit(2); }
if (!fs.existsSync(REF)) { console.error('Chưa có ' + REF + ': cargo build --release -p rawpick-core --example gpu_ref'); process.exit(2); }
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'kiem-tra-gpu-'));

const server = http.createServer((q, r) => {
  if (q.url === '/gpu.js') { r.writeHead(200, { 'content-type': 'text/javascript' }); return r.end(fs.readFileSync(path.join(ROOT, 'app/ui/gpu.js'))); }
  if (q.url.startsWith('/src/')) { r.writeHead(200, { 'content-type': 'application/octet-stream' }); return r.end(fs.readFileSync(path.join(tmp, path.basename(decodeURIComponent(q.url.slice(5)))))); }
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<html><body><canvas id="rtGpu" hidden></canvas><script src="/gpu.js"></script></body></html>');
});

server.listen(0, '127.0.0.1', async () => {
  const port = server.address().port;
  const b = await chromium.launch({ args: ['--enable-unsafe-webgpu', '--use-webgpu-adapter=swiftshader', '--disable-gpu-watchdog', '--use-angle=vulkan', '--enable-features=Vulkan', '--use-vulkan=swiftshader'] });
  const page = await b.newPage();
  page.on('console', (m) => { if (m.type() !== 'log') console.log('trang:', m.text()); });
  await page.goto(`http://localhost:${port}/`);
  let bad = 0;
  for (const [pi, photo] of photos.entries()) {
    const src = `p${pi}.src`;
    execFileSync(REF, ['dump', photo, path.join(tmp, src)]);
    console.log(path.basename(photo));
    for (const [name, over] of Object.entries(SCEN)) {
      const dev = Object.assign(structuredClone(DEV0), over);
      const json = path.join(tmp, 'dev.json');
      fs.writeFileSync(json, JSON.stringify(dev));
      const size = execFileSync(REF, ['cpu', path.join(tmp, src), json, path.join(tmp, 'cpu.rgb')]).toString().trim();
      const cpu = fs.readFileSync(path.join(tmp, 'cpu.rgb'));
      const b64 = await page.evaluate(async ([src, dev]) => {
        if (!window.__src || window.__src !== src) {
          const buf = await (await fetch('/src/' + src)).arrayBuffer();
          window.__src = src;
          window.st = { sid: 1 };
          window.T = { core: { invoke: async () => buf } };
          GPU.allowSoft = true;
          if (!(await gpuReady())) throw new Error(GPU.why);
          GPU.photo = null;
          await gpuLoadPhoto(1, src);
        }
        const P = GPU.photo, d = GPU.device;
        const U1 = gpuUniform(P, { dev }, 1);
        d.queue.writeBuffer(P.uni, 512, U1.u);
        d.queue.writeBuffer(P.curves, 4096 * 4, U1.curves);
        const enc = d.createCommandEncoder();
        const pass = enc.beginComputePass();
        gpuEncodeDevelop(pass, P, U1.flags, 1);
        pass.end();
        const rb = d.createBuffer({ size: P.n * 4, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
        enc.copyBufferToBuffer(P.g, P.n * 4, rb, 0, P.n * 4);
        d.queue.submit([enc.finish()]);
        await rb.mapAsync(GPUMapMode.READ);
        const out = new Uint8Array(rb.getMappedRange()).slice();
        rb.unmap();
        rb.destroy();
        if (GPU.state !== 'ready') throw new Error('GPU ' + GPU.state + ' ' + GPU.why);
        let s = '';
        for (let i = 0; i < out.length; i += 0x8000) s += String.fromCharCode.apply(null, out.subarray(i, i + 0x8000));
        return btoa(s);
      }, [src, dev]);
      const gpu = Buffer.from(b64, 'base64');
      const n = cpu.length / 3;
      if (gpu.length !== n * 4) { console.log(`  ${name}: khác cỡ (${size})`); bad++; continue; }
      const hist = new Array(256).fill(0);
      let sum = 0;
      for (let i = 0; i < n; i++) for (let c = 0; c < 3; c++) { const d = Math.abs(gpu[i * 4 + c] - cpu[i * 3 + c]); hist[d]++; sum += d; }
      let acc = 0, p99 = 0, max = 0;
      for (let d = 0; d < 256; d++) { if (hist[d]) max = d; acc += hist[d]; if (!p99 && acc >= n * 3 * 0.99) p99 = d || 0.5; }
      p99 = Math.floor(p99);
      const mean = sum / (n * 3);
      const ok = mean <= 0.05 && p99 <= 1;
      if (!ok) bad++;
      console.log(`  ${ok ? 'đạt ' : 'LỆCH'} ${name.padEnd(11)} trung bình ${mean.toFixed(3)}/255, 99% <= ${p99}, lớn nhất ${max}`);
    }
  }
  await b.close();
  server.close();
  fs.rmSync(tmp, { recursive: true, force: true });
  console.log(bad ? `${bad} kiểu chỉnh lệch` : 'GPU khớp CPU');
  process.exit(bad ? 1 : 0);
});
