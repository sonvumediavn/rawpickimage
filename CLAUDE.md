# Son Vu Media (trước là SonVu Raw Pick): kiến trúc tham chiếu (5 Phase)

Tài liệu tham chiếu xuyên suốt cho mọi phiên làm việc trên repo này. Đặc tả gốc do anh Sơn (Duong) gửi
ngày 2026-12-12, gồm 5 Phase. Mỗi mục ghi **đặc tả** và **hiện trạng trong repo**, để không làm lại thứ đã có.
Trả lời người dùng bằng tiếng Việt.

## Nguyên tắc chung

- Ứng dụng desktop **Tauri v2**: lõi Rust trong `core/` (crate `rawpick-core`), vỏ ứng dụng trong
  `app/src-tauri/`, giao diện web trong `app/ui/` (HTML/CSS/JS thuần, không có bước build npm).
- Chạy hoàn toàn trên máy, không gửi ảnh đi đâu. Máy văn phòng, Windows 10/11: AI và màu khi lưu, xem ảnh chạy trên card đồ hoạ khi có
  (ONNX Runtime + DirectML; wgpu + DirectX 12; mọi card DirectX 12), không có thì CPU; mọi đường card đều có đường CPU dự phòng (xem «Card đồ hoạ»).
- **Không bao giờ sửa, chuyển hay xoá file gốc** trừ khi người dùng chọn «Chuyển»; mọi bản xuất là bản sao
  có kiểm tra checksum. Thư mục xuất: `<thư mục gốc>_anh chon`.
- Chỉ đóng gói bản cài Windows (Mac khi được yêu cầu, `-f mac=true`).
- Giấy phép model (app dùng cho kinh doanh): **không dùng** InsightFace / SCRFD (trọng số chỉ cho nghiên cứu),
  TOPIQ / LIQE, BiSeNet học trên CelebAMask-HQ, SegFormer của NVIDIA (phi thương mại), YOLOv8-Pose (AGPL-3.0,
  buộc mở mã cả app). Dùng YuNet + SFace (Apache-2.0), MediaPipe Face Mesh / Pose / selfie_multiclass
  (Apache-2.0), RTMPose (Apache-2.0), CLIP OpenAI / LAION (MIT), LaMa / MobileSAM (Apache-2.0),
  BiRefNet (MIT, nặng ~180 MB bản lite).
- Tên app «Son Vu Media» (đổi 2026-12-13, commit f87e45c); identifier vẫn `vn.sonvumedia.rawpick` nên dữ liệu
  người dùng không đổi chỗ.
- Chạy `cargo test -p rawpick-core` (profile test, có kiểm tra tràn số) trước khi đẩy.

## Cấu trúc thư mục

```
rawpickimage/
├── CLAUDE.md                 tài liệu này
├── Cargo.toml                workspace: core, app/src-tauri
├── core/                     rawpick-core: toàn bộ xử lý ảnh và AI, không phụ thuộc giao diện
│   └── src/
│       ├── exif.rs           đọc TIFF/EXIF thuần Rust (CR2/CR3/NEF/ARW/RAF/DNG/ORF/RW2…)
│       ├── preview.rs        bóc JPEG nhúng lớn nhất trong RAW (không giải mã RAW), xoay đúng chiều
│       ├── analyze.rs        quét thư mục (rayon), ghép RAW+JPEG+XMP theo tên, phân tích từng ảnh
│       ├── metrics.rs        phơi sáng, độ nét Laplacian theo ô, nhiễu, bố cục, resize SIMD
│       ├── faces.rs eyes.rs faceid.rs mesh.rs pose.rs   YuNet, mắt, SFace, lưới mặt, dáng người
│       ├── aesthetic.rs visual.rs scene.rs              NIMA, vector hình ảnh, loại cảnh
│       ├── cull.rs           quyết định Chọn / Xem lại / Loại, gom liên thanh, 3 thể loại chụp
│       ├── infer.rs          chạy model ONNX: ONNX Runtime (DirectML trên card, hoặc CPU), lùi về tract
│       ├── gpu.rs gpu.wgsl   thanh màu Camera Raw trên card (wgpu, DirectX 12), lùi về CPU
│       ├── options.rs        công tắc tính năng, `ShootMode`
│       ├── learn.rs lesson.rs selftune.rs              học gu người dùng
│       ├── rating.rs         đọc sao trên máy ảnh (EXIF/XMP nhúng/sidecar)
│       ├── xmp.rs            đọc/ghi sidecar .xmp: xmp:Rating, xmp:Label, lr:hierarchicalSubject
│       ├── export.rs         xuất ảnh chọn, kiểm tra CRC32
│       ├── meta.rs           EXIF gốc + hồ sơ màu sRGB cho mọi ảnh xuất (JPG/TIFF/PNG/WebP)
│       ├── rawdev.rs develop.rs lut.rs                 giải mã RAW thật (rawler), chỉnh màu, LUT
│       ├── rawcolor.rs recipe.rs                      nhiệt độ màu K theo ma trận máy ảnh, thông số riêng từng ảnh
│       ├── people.rs         nhóm Nữ/Nam/Trẻ em/Người lớn tuổi, người trong album (Phase 5)
│       ├── retouch.rs denoise.rs fabric.rs crop.rs     chỉnh da, khử nhiễu, ủi nếp vải, crop
│       └── retouch/reshape.rs plate.rs cdb.rs makeup.rs glare.rs   nắn mặt/dáng, phông nền AI vá, Crop-Delta-Blend, trang điểm, lóa kính
├── app/
│   ├── src-tauri/src/        main.rs (lệnh Tauri, phiên, bộ đệm), web.rs (truy cập từ xa), retouch_ui.rs
│   └── ui/                   index.html, app.js (lọc ảnh), retouch.js (chỉnh ảnh), gpu.js (xem trước GPU), style.css
├── models/                   model ONNX đi kèm bản cài
├── ort/                      ONNX Runtime + DirectML.dll (scripts/fetch-ort.sh, không lưu trong git)
└── scripts/                  tải model, công cụ phụ; kiem-tra-gpu/ so gpu.js với develop.rs
```

## Phase 1: Core Speed, RAM Pre-fetcher & XMP

Đặc tả: quét thư mục đa luồng, bóc JPEG nhúng trong RAW bằng Rust thuần (~15–30 ms/ảnh), thumbnail bằng
`rayon` + `fast_image_resize`, bộ đệm đĩa, tải trước vào RAM 10 ảnh phía trước + 5 ảnh phía sau,
Grid + Loupe, phím một tay (`1-5` sao, `P` chọn, `X` loại, tự sang ảnh kế), đọc/ghi `.xmp`.

Hiện trạng:
- Đã có: `preview.rs` + `exif.rs` (Rust thuần, không LibRaw/ExifTool), thumbnail đa luồng, bộ đệm phiên
  (JSON + thư mục thumbnail trong `%LOCALAPPDATA%\vn.sonvumedia.rawpick`), lưới + xem ảnh lớn, P/X/U.
- Thêm 2026-12-12: `xmp.rs`; sao 1–5 và nhãn màu trong app; tự chuyển ảnh; tải trước 10/5; ghi XMP khi xuất.
- Quyết định: **giữ giao diện JS hiện có** thay vì viết lại React/Tailwind, **giữ bộ đệm JSON** thay vì SQLite
  (đủ nhanh cho show 3.000+ ảnh; chỉ chuyển SQLite khi cần truy vấn chéo nhiều show).
- Thêm 2026-12-22: CR3 đọc EXIF từ hộp CMT1/CMT2 trong `moov` (trước đó CR3 không có giờ chụp, hướng xoay vì JPEG
  nhúng của CR3 không mang EXIF); bộ đệm ảnh lớn của trình xem là LRU 80 ảnh (dùng lại thì thành mới nhất).

## Phase 2: Basic AI & Instant 1:1 Loupe

Đặc tả: AI chạy nền sau khi nhập (gom liên thanh, nhắm mắt, nét theo 3 Profile); khung soi mặt / điểm lấy
nét EXIF ở 1:1 ở góc màn hình; so sánh 2–4 ảnh cùng nhóm, zoom/pan đồng bộ.

Hiện trạng: AI đã có và chạy bằng `tract` (ONNX thuần Rust, CPU). Gom liên thanh theo thời gian + vector hình
ảnh; nhắm mắt bằng YuNet + mạng mắt + lưới mặt; nét toàn ảnh và nét ở mắt.
3 Profile (`options::ShootMode`): `Event` (Cưới/Sự kiện), `Studio` (chân dung/thời trang), `Product`.
- Event: loại nhắm mắt, 1 tấm/nhóm liên thanh, quota theo người, chia khoảnh khắc theo giờ.
- Studio: giữ ≥3 biến thể mỗi nhóm, nhắm mắt chỉ cảnh báo, mắt mềm → Xem lại, nét < 3.5 loại.
- Product: bỏ qua khuôn mặt, nhóm theo góc (cửa sổ 300 s), nét < 5.5 loại, kém tấm nét nhất cùng góc
  ≥ 1.5 điểm → loại (rung nhẹ).
Còn thiếu: điểm lấy nét đọc từ EXIF (maker note Canon/Sony/Nikon), CLIP để gom nhóm (đã có kế hoạch).
`ort` + DirectML: có từ 2026-12-23 (xem «Card đồ hoạ»).

## Phase 3: Pro Studio & Smart Workflow

Đặc tả: tethering theo thời gian thực; cảnh báo trước khi xuất khi một chuỗi ảnh liên tiếp bị loại hết;
tinh chỉnh độ khắt khe theo lịch sử chọn/xoá.

Hiện trạng: «Chế độ sự kiện trực tiếp» theo dõi thư mục (dùng được cho tethering); học gu (`learn.rs`,
`selftune.rs`) đã có. Cảnh báo trước khi xuất: thêm 2026-12-12.
Thêm 2026-12-30 («Duyệt theo nhóm», anh Sơn chọn sau khi thấy sửa AI lâu hơn tự chọn):
- Nút «Duyệt theo nhóm» (phím B, `openGroups` trong app.js): đi từng nhóm, ảnh lỗi chắc chắn (trừ trùng, điểm thấp, đủ ảnh)
  không hiện. Nhóm = loạt cùng cảnh (`Verdict.series`) hoặc tối đa 6 ảnh lẻ cùng khoảnh khắc. Enter đồng ý, số 1–9 chọn tấm
  (loạt) hoặc bật/tắt (ảnh lẻ), Shift+số giữ thêm, X bỏ cả nhóm, Tab để sau. Lệnh `decide_group` ghi mọi tấm của nhóm là
  lựa chọn tay, gắn nhãn loạt (`pipeline::series_tag` = đường dẫn tấm đầu loạt), nên đồng ý cũng dạy AI.
- «AI đoán trúng x/y nhóm gần đây»: so tấm AI chọn trước khi anh đổi với tấm anh giữ, chỉ loạt, lưu `localStorage` theo phiên.
- `Verdict.unsure`: hai tấm dùng được đầu loạt cách nhau < 0,3 điểm → «AI chưa chắc».
- `learn::train_rank` học thêm hướng CLIP (dáng, cử chỉ, nét mặt) từ tấm bỏ sang tấm giữ trong loạt (phân biệt chéo theo
  5 phần loạt), chỉ dùng khi xếp đúng hơn trên loạt chưa học; `rank_acc` là tỷ lệ đúng trên loạt giữ lại (`rank_test` cặp).
Thêm 2026-12-30 (anh Sơn: «có những cái AI nhìn ko đẹp nhưng nó lại là khoảnh khắc đẹp»):
- `Verdict.maybe_moment`: ảnh bị loại vì lỗi khoảnh khắc chịu được (nhắm mắt, mờ, sáng tối, nghiêng, bố cục, nhiễu) mà có cảm xúc
  (`cull::maybe_moment`: giống khoảnh khắc anh đã giữ, CLIP ≥ 0,86 trung bình 2 tấm gần nhất; bắt tay/trao quà; cảnh Khoảnh khắc
  hoặc Tương tác; nhân vật chính cười ≥ 0,7) thì vẫn hiện trong «Duyệt theo nhóm» (nhãn «Khoảnh khắc?») và mục bên phải
  «Có thể là khoảnh khắc»; ghi chú «Có thể là khoảnh khắc: …».
- Phím M / nút «♥ Khoảnh khắc» trong «Duyệt theo nhóm»: giữ tấm vì cảm xúc. `Sample.moment`: không vào bộ học giữ/bỏ, xếp hạng
  trong loạt hay ngân hàng so hình (không dạy rằng ảnh mờ là đẹp), chỉ dùng cho `Profile::moment_like`.
Thêm 2026-12-30 (lấy ý tưởng từ app MIT khác, tài liệu https://claude.ai/artifact/94brAcHJgdh2pHZn6Va8zD):
- «Mặt từng người» trong «Duyệt theo nhóm» (như «Choose the frame» của cullmate): loạt ≥ 2 tấm có mặt chính đủ lớn thì bên phải
  ảnh lớn có mỗi tấm một hàng, mỗi người một ô (tối đa 8, người của tấm có nhiều mặt chính nhất, tấm khác lấy mặt gần chỗ đó nhất
  trong 0,6 bề rộng mặt). Viền đỏ nhắm mắt, vàng miệng xấu/quay đi/cúi; bấm hàng là chọn tấm. Cắt từ ảnh xem trước (12 tấm đầu).
- «Kiểm tra ảnh bị bỏ» (phím K, nút; tự mở một lần khi duyệt hết nhóm; như «Spot check» của photo-picker): 12 ảnh bị loại vì lỗi rõ
  (không hiện trong lúc duyệt), trộn các lý do. Tấm giữ: `set_decisions` chọn (sửa luôn luật mắt), giữ vì khoảnh khắc: `decide_group`;
  tấm còn lại: `set_decisions` đúng quyết định cũ (thành lựa chọn tay, không hiện lại). Tỷ lệ bỏ nhầm lưu `localStorage` `grSpot:<phiên>`.
- Không đưa vào: OCEC (mắt mở/nhắm của PINTO, MIT) chỉ đúng 47/56 mắt thật khi cắt theo điểm mắt YuNet; VSDLM trùng `talking()`;
  HSC học từ FER2013 (ảnh lấy từ web).

## Phase 4: RAW Develop & AI Editing Engine

Đặc tả: hai tầng (Culling dùng JPEG nhúng; Develop chỉ bật trên ảnh đã chọn). Giải mã RAW đầy đủ sang f32
tuyến tính, pipeline `wgpu` + WGSL 60 FPS, `lcms2`, `lensfun`, mặt nạ AI (BiRefNet / MobileSAM), xoá vật thể
(PatchMatch / LaMa). `EditRecipe` không phá huỷ, lưu JSON + `crs:` trong `.xmp`. Proxy 2K/4K khi xem vừa
khung, độ phân giải gốc khi zoom 100% / xuất. Basic tone, WB, Presence, Tone Curve, HSL 8 dải, Color Grading
3 bánh xe, LUT `.cube`, preset, crop/xoay/phối cảnh, mặt nạ cục bộ, đồng bộ hàng loạt, hàng đợi xuất.

Thiết kế chi tiết: https://claude.ai/artifact/Q4wgds2tdZi3L33tKoSE5B

Điều chỉnh so với đặc tả:
- RAW: giữ `rawler` (Rust thuần, LGPL-2.1) thay vì `libraw-rs` (cần C++), chỉ đổi đầu ra sang f32 tuyến tính.
- `lensfun` là LGPL-3, cần GLib, dữ liệu CC-BY-SA: chép mô hình méo ống kính sang Rust thay vì link thư viện.
- `wgpu` cần DX12/Vulkan; máy nâng từ Win7 có thể không có, nên luôn giữ đường CPU dự phòng. Texture tối đa
  8192 px nên ảnh 45 MP phải xử lý theo ô (tile).

Hiện trạng: tab «Chỉnh ảnh» và «Màu kiểu Camera Raw»: giải mã RAW thật bằng `rawler` (`rawdev.rs`), chỉnh màu
(`develop.rs`, `lut.rs`), crop ghi `crs:` vào `.xmp` (`crop.rs`), copy/dán thông số (Ctrl+C/V), bắt màu theo ảnh mẫu.
Thêm 2026-12-13 (bước 1–2 của thiết kế):
- RAW thành số tuyến tính 16 bit (`rawdev::Linear`, ×16384); cân bằng trắng theo K/tint thật của máy ảnh
  (`rawcolor.rs`: ma trận D65/A, 1,5 mired mỗi nấc, hiện «5313 K → 6982 K»), dựng lại vùng cháy sáng, phơi sáng
  trong ánh sáng tuyến tính. Phần AI (da, nốt ruồi…) làm trên ảnh «như lúc chụp» rồi chuyển sang bằng `rawdev::rebase`.
- Thông số riêng từng ảnh (`recipe.rs`, `<phiên>/retouch/chinh-rieng.json`, chỉ lưu phần khác mặc định), chấm đỏ
  trên dải ảnh; lưu nhiều ảnh có lựa chọn giữ thông số riêng của từng ảnh.
- Lưu ảnh RAW ghi `crs:` (Temperature/Tint thật, Exposure2012, tone, HSL…) vào `.xmp` cạnh ảnh (`xmp::write_develop`),
  không ghi đè chỉnh sửa của Lightroom, bỏ qua DNG (Lightroom đọc thông số trong file DNG).
- Xem trước GPU khi kéo thanh màu: `app/ui/gpu.js` (WebGPU của WebView2), WGSL chép y hệt `develop.rs` +
  `rawdev::render` (kiểm bằng `scripts/kiem-tra-gpu/run.js`, lệch trung bình < 0,01/255). Ảnh hiện = ảnh CPU gần
  nhất × (GPU mới / GPU cũ) nên giữ phần chỉnh da của CPU; nhả chuột thì ảnh CPU thay vào. Tự tắt khi zoom, nền
  trong suốt / màu trơn, card giả lập (không driver) hoặc card chậm (3/5 khung > 120 ms). Lệnh Tauri `bin` trả byte
  (`retouch_gpu_source`, `file_bytes`); bản web `POST /api/bin/<lệnh>`. Thử trên Linux: Chromium cần
  `--use-angle=vulkan --enable-features=Vulkan --use-vulkan=swiftshader`, thiếu là mất card khi vẽ lên canvas.
- Xuất ảnh vẫn chạy CPU (giống hệt xem trước). Đổi 2026-12-23: màu chạy trên card khi có (xem «Card đồ hoạ»).
Thêm 2026-12-22 (đối chiếu đặc tả «portrait-retouch-app»):
- LUT `.cube` nội suy tứ diện (`Lut::at`, như Resolve/Photoshop): màu xám chỉ trộn từ các điểm xám của lưới.
- Lưu ở «Chỉnh ảnh»: hộp thoại chọn JPG/TIFF/PNG, chất lượng, cạnh dài (Lanczos-3, không phóng to), thư mục, giữ EXIF
  (nhớ trong `localStorage` `rtSaveAs`). Thư mục mặc định «… anh chinh» là của app: lưu lại thì thay bản cũ; thư mục tự chọn
  không bao giờ ghi đè (thêm _2); không cho lưu vào thư mục chứa ảnh gốc. Ảnh nền trong suốt chọn JPG thì thành PNG.
  Hai ảnh cùng lúc khi máy ≥ 4 nhân (`save_workers`, mỗi ảnh 45 MP cần ~1 GB): nhanh ~1,8 lần trên máy thử.
- Mọi ảnh xuất (Chỉnh ảnh, chuyển định dạng) mang EXIF gốc chép từng thẻ (`meta.rs`: IFD0 chỉ giữ máy, ngày, tác giả,
  bản quyền; Exif IFD bỏ maker note, Interop, vùng chủ thể, độ phân giải cảm biến; Orientation 1, ColorSpace sRGB, kích thước
  mới; GPS giữ nguyên; không thumbnail) và hồ sơ sRGB v2 tự tạo (~2,5 KB, đường cong 1024 điểm). Ảnh đăng fanpage chỉ
  nhúng ICC, không EXIF (không lộ GPS, số máy).
Chưa có: `lcms2` (đọc hồ sơ màu của ảnh vào, ví dụ JPEG Adobe RGB; ảnh ra đã nhúng sRGB), méo
ống kính, mặt nạ cục bộ, xoá vật thể, hàng đợi xuất.

## Phase 5: AI Portrait & Commercial Retouch Engine

Đặc tả: retouch kiểu Evoto/MagiMir, Crop-Delta-Blend (chỉ xử lý vùng cắt, cộng bản đồ chênh lệch về ảnh gốc),
tách tần số giữ lỗ chân lông, nhóm nhân vật Female/Male/Child/Senior với thông số riêng và ghi đè theo
khuôn mặt, nắn mặt/dáng có bảo vệ phông nền, khử lóa kính, tia máu mắt, trắng răng, tóc con, ủi nếp vải,
trang điểm AI, đồng bộ hàng loạt theo nhóm.

Thiết kế chi tiết: https://claude.ai/artifact/QfH7GLLi6bCB3tG8Fu3Pmj

Điều chỉnh so với đặc tả:
- Crop-Delta-Blend: delta từ model 512 px rồi phóng to chỉ hợp với sửa tần số thấp (màu da, quầng mắt).
  Xoá mụn, tóc con phải làm ở 1:1 quanh từng vết, nếu không lỗ chân lông chỗ đó bị nhoè.
- Nhóm Nữ/Nam/Trẻ em/Người lớn tuổi: gán theo danh tính (SFace; đánh dấu cô dâu một lần là áp cho cả album).
  Đoán giới tính/tuổi chỉ để gợi ý, vì model thương mại hiếm và đoán sai rất khó chịu.

Hiện trạng: `retouch.rs` đã có làm mịn da tách tần số, Dodge & Burn, xoá nốt ruồi (MI-GAN), nắn mặt/dáng
tự động, ủi nếp quần áo (`fabric.rs`), mặt nạ người (selfie multiclass), lưới 478 điểm. Chạy CPU.
Thêm 2026-12-16 (bước 1 của thiết kế: nhóm và người):
- `people.rs`: album theo phiên (`<phiên>/retouch/nguoi.json`). Nhóm «Theo ảnh» (dùng thanh trượt của ảnh),
  Nữ, Nam, Trẻ em, Người lớn tuổi; mặc định lấy từ các preset đối tượng cũ. Thứ tự áp: thanh của ảnh → nhóm →
  riêng người đó (mọi ảnh) → chỉ mặt này (ảnh này). 40 thanh trong `FACE_KEYS` áp theo từng mặt; ánh sáng, màu,
  nền, Camera Raw, chiều cao vẫn theo cả ảnh.
- Nhận lại người ở ảnh khác bằng SFace: giống nhất ≥ `faceid::SAME_PERSON` (0,45) và hơn người thứ hai ≥ 0,05,
  mỗi người chỉ một mặt mỗi ảnh, đánh dấu tay được ưu tiên; giữ tối đa 12 mẫu mỗi người. Mặt đọc ở cỡ xem trước
  1600 px (cả lúc lưu) để kết quả giống nhau.
- `Settings.per_face` (không lưu JSON) mang thông số từng mặt; pipeline dùng `s.face(i)` / `s.any(f)`. Nắn dáng
  vẫn một người mỗi ảnh: người có mặt lớn nhất mà thông số cần nắn dáng.
- Giao diện: khung «Người trong ảnh» (tab Làm đẹp, Tạo dáng): bấm mặt trên ảnh để chọn, gán nhóm, đặt tên,
  «Không phải người này», «Không chỉnh mặt này», phạm vi thanh trượt 4 mức. Lệnh `retouch_people`,
  `retouch_people_view`.
Thêm 2026-12-16 (bước 2: nắn mặt/dáng giữ phông nền thẳng, công tắc «Giữ phông nền thẳng», `keepBg`, mặc định bật):
- `retouch/reshape.rs`: mọi phép nắn mặt và dáng (đẩy, bóp eo/tay/chân, kéo cao) ghi thành một `Reshape`, ghép
  thành một trường dịch chuyển, lấy mẫu ảnh một lần. Có phông nền thì `out(p) = S(q) + (1 − M(q))·(B(p) − B(q))`:
  S ảnh, q điểm lấy mẫu, M mặt nạ người, B phông nền (ảnh thật, sau lưng người là phần AI vá). Chỉ dùng khi nền
  «Giữ nguyên» và mọi điểm neo (mũi, ngực, hông) nằm trong người (M ≥ 0,5); không thì cả ảnh cong như trước.
  Nền trong suốt: alpha nắn theo người. Nắn chạy sau bước đổi nền, trước hiệu ứng.
- `retouch/plate.rs`: phông nền sau lưng người. MI-GAN vá một dải dọc viền người (rộng theo chỗ dịch xa nhất,
  ít nhất 28 px), phần người còn lại được tô bằng màu nền quanh đó (pull-push nội suy song tuyến, không thành
  khối, nếu không MI-GAN vẽ thêm hộp, cửa không có thật). Làm ở cạnh dài 800 px (cỡ ảnh Places2 mà MI-GAN học;
  1600 px thì vệt vá bị nhoè, chậm gấp 3), ô 512 nhớ theo ảnh nên kéo thanh không chạy lại model; phóng to thì
  thêm hạt nhiễu bằng độ nhiễu của nền quanh đó. Màu của phần vá đi qua cùng các bước màu với ảnh.
- Cần mô hình tách người `u2net_human_seg.onnx` (176 MB, tải trong app, nút ở nhóm «Mô hình toàn thân»). Lần đầu
  mỗi ảnh ~9 giây trong máy thử 4 nhân (mặt nạ ~5,5 s, vá ~2,5 s); lúc kéo thanh không đợi mặt nạ (nền cong
  tạm), nhả chuột mới giữ phông.
Thêm 2026-12-16 (bước 3: Crop-Delta-Blend):
- `retouch/cdb.rs`: module chung cho model mặt: `FaceCrop::around` (hộp mặt + lề, vuông, vượt mép ảnh thì lặp điểm
  mép, model không bao giờ thấy mặt bị kéo méo), `to_model` (Lanczos-3), `Delta` (đầu ra trừ đầu vào ở cỡ model),
  `Delta::up` (Catmull-Rom 16 điểm về điểm ảnh gốc), `blend_delta` (cộng trong sRGB, mờ mép 4%).
- AI làm đều da (`ai_skin`, 512) và AI tìm mụn (`ai_spots`, 768) đã chuyển sang: kết quả như cũ với mặt giữa ảnh
  (lệch trung bình 0,05/255), mặt bị mép ảnh cắt hết vệt tối lớn do model thấy mặt bị kéo dẹt.
- Ảnh trong pipeline sau develop là sRGB 8 bit nên delta tính bằng số thực rồi cộng vào ảnh 8 bit (chưa có ảnh f16
  xuyên suốt); phần AI vẫn làm trên ảnh «như lúc chụp» rồi `rawdev::rebase` cho RAW.
Thêm 2026-12-16 (bước 4: tia máu mắt và trang điểm, `retouch/makeup.rs`, không cần model, chỉ cần lưới mặt):
- «Xoá tia máu mắt» (`redVeins`, nhóm Đẹp ngũ quan): trong lòng trắng (trong mí, lùi khỏi mép mí, ngoài mống
  mắt, tránh góc hồng phía mũi), điểm nào đỏ hơn lòng trắng ngay quanh nó (làm mờ có trọng số, hai lượt để tia máu
  không tự nhuộm mẫu của nó) thì kéo về màu đó. Mảng hồng rộng ở góc mắt giữ nguyên; mắt sạch không đổi điểm nào.
- Trang điểm (nhóm «Trang điểm»): son (`lipstick`, `lipstickColor`) thay màu môi bằng màu đã chọn theo sáng tối
  của từng điểm, giữ vân môi và vệt bóng, chừa răng và lòng miệng; má hồng (`blush`, `blushColor`) và phấn mắt
  (`eyeshadow`, `eyeshadowColor`) là lớp màu nhân vào da, giữ lại một phần độ sáng, mép mềm, không dính mắt,
  lông mày, môi, tóc; lông mày (`browFill`) lấp khe giữa các sợi bằng màu sợi quanh đó, chỉ ở chỗ có lông thật
  (viền lông mày của lưới thô, tô theo viền là lộ khối). Màu lưu dạng `#rrggbb`, thuộc từng khuôn mặt (nhóm Nữ…).
- Tâm má hồng = trung bình điểm lưới 50/101/118 (bên phải người trong ảnh), 280/330/347 (bên trái).
- Không có lưới mặt thì không trang điểm. Kiểm thử thật: `core/tests/makeup_model.rs` (ảnh NASA trong repo).
Thêm 2026-12-16 (bước 5: «Khử lóa kính», `glassesGlare`, nhóm Đẹp ngũ quan, `retouch/glare.rs`, không có model riêng):
- Gọng kính: `FaceParser::parse_eyes` chạy selfie multiclass trên ô vuông 2,6·ed quanh hai mắt (lệch xuống 0,15·ed);
  ở cỡ đó lớp 5 «phụ kiện» vẽ rõ gọng, cả mặt thì chỉ thấy vài đoạn. Chỉ tạo khi thanh này > 0 (`FaceExtra::glasses`,
  app: `add_glasses`, 6 mặt lớn nhất).
- Tròng kính: 96 tia từ mỗi con ngươi, quy hoạch động khép kín (mỗi tia lệch tối đa 2 nấc) theo mép trong của gọng,
  hoặc mép ngoài trừ bề rộng gọng khi kính mờ; không qua sống mũi (điểm lưới 168), trong một elip cỡ tròng, luôn bao
  trọn con mắt (cách viền mắt ít nhất 0,03·ed; tóc che gọng từng làm viền cắt ngang khoé mắt). Nhận là kính khi thấy
  gọng trên ≥ 40% tia (tóc che được tới một nửa gọng; mặt không kính thấy 0%), bán kính giữa ≥ 0,18·ed. Mặt không kính
  không đổi điểm nào.
- Vệt lóa sáng (flash, cửa sổ): trong tròng, mọi kênh ≥ 0,8 sRGB, trắng hơn da mặt (G/R, B/R cao hơn ngưỡng da + 0,05),
  sáng ≥ 1,25 lần da sau kính, tránh mắt, lông mày, tóc; vá bằng MI-GAN như xoá mụn (`fill_ai`, chung với `ai_blemishes`),
  chừa mép gọng. Phủ quá 40% tròng (mặt cháy sáng) thì không vá.
- Ánh màu/trắng mờ của kính: so màu da sau kính (làm mờ 0,03·ed) với màu da của chính mặt đó (bách phân vị 97%, 85% khi
  thanh 100, tính cả chỗ bóng da), phần vượt giải thích trước bằng ánh trắng rồi ánh xanh lá/xanh dương, trừ trong ánh sáng
  tuyến tính, không quá 80% giá trị tối nhất quanh đó. Không đọc trên mắt, mí, quầng mắt, lông mày (phấn mắt, kẻ mắt,
  quầng thâm không phải ánh kính) mà mang vào từ da quanh; chỗ không có da để so thì không trừ.
- Kính râm (da sau kính tối hơn 0,35 lần da mặt): chỉ vá vệt lóa, không trừ ánh màu.
- Chạy trong `ai_fill_pass` trước xoá mụn, trên màu như lúc chụp (RAW: `rawdev::rebase`); `FillKey` có `glare`.
- Kết quả: kính sạch đổi trung bình ~1/255 trong tròng, tối đa 8/255 trên ảnh thật; vệt flash trên da vá gần sạch;
  ánh màu trong khoảng màu da của chính mặt đó (xanh nhẹ trên da xám) và phản chiếu có hình sắc nét (cửa sổ) chỉ nhạt
  bớt; chỗ lóa đè lên chính con mắt không vẽ lại. Kiểm thử: `core/tests/glare_model.rs` (kính vẽ lên ảnh NASA).
Thêm 2026-12-22: mặt nạ người (đầu ra 320×320 của u2net) lưu đĩa ở `<phiên>/retouch/mat-na/<file_key>-<cỡ>-<giờ sửa>-u2net.png`
(PNG 16 bit): xem trước, phóng to và lưu dùng chung, mỗi ảnh chỉ chạy model một lần (mở lại ảnh 16 s → 0,7 s; lúc lưu không tách lại).
Bước 6 (GPU cho nắn dáng và Crop-Delta-Blend), đo 2026-12-16: chưa cần. Nắn mặt + dáng trên CPU ~20 ms ở ảnh 1,8 MP
(cỡ xem trước), ~0,75 s ở ảnh 24 MP khi xuất; phần chậm là các model AI (mặt nạ người ~5,5 s, vá phông nền ~2,5 s lần đầu
mỗi ảnh, máy thử 4 nhân), GPU cho phép nắn không làm nhanh hơn thấy được. Bước 7 (`ort`): mọi model vẫn chạy được bằng
`tract` nên chưa cần; chỉ thêm `ort` + DirectML nếu cần tăng tốc model AI bằng card đồ hoạ (bản cài nặng thêm ~50 MB).
Đổi 2026-12-23: anh Sơn chọn thêm AI bằng card đồ hoạ, xem «Card đồ hoạ».
Chưa có: nắn dáng, Crop-Delta-Blend trên card (đo thấy chưa cần, xem trên).

## Đặc tả 2026-12-22 («portrait-retouch-app»)

Anh Sơn gửi sơ đồ và đặc tả React + TypeScript + Vite, `ort` + CUDA/CoreML, BiSeNet, `wgpu`, `rayon`, chia 4 Phase; trên thẻ
chọn anh chọn **nâng cấp app hiện có, chỉ bổ sung phần thiếu**. Đã bổ sung (xem các mục 2026-12-22 ở trên): EXIF + ICC khi
xuất, xuất TIFF/PNG, chọn cỡ và thư mục, lưu song song, LUT tứ diện, mặt nạ lưu đĩa, LRU. Giữ có chủ ý: giao diện JS thuần;
`tract` CPU thay `ort` + CUDA (máy văn phòng không có card NVIDIA, bản cài nhẹ); không dùng BiSeNet (trọng số học trên
CelebAMask-HQ, phi thương mại) mà selfie multiclass + lưới 478 điểm; xuất bằng CPU (đổi 2026-12-23: card khi có; giống hệt xem trước, chạy cả máy không
card); model tải trong app thay vì Git LFS.

## Card đồ hoạ (2026-12-23)

Anh Sơn gửi lại đặc tả trên và chọn «Thêm xuất ảnh, AI bằng card đồ họa» (vẫn app hiện có), rồi «App sẽ dùng cho nhiều máy, nên
tích hợp các loại card đi»: Intel (cả card liền trong CPU), AMD, NVIDIA; máy không có card vẫn chạy.
- `core/src/infer.rs`, `Net`: ONNX Runtime 1.24.4 (Microsoft, MIT) nạp lúc chạy (`ort` 2.0.0-rc.15, `load-dynamic`, `api-24`;
  bản DirectML của ORT dừng ở 1.24.x), không link, không tải khi build. Windows: DirectML trên mọi card DX12. Chọn card qua DXGI:
  bỏ card ảo của Windows (cờ software, hãng 0x1414), lấy card có nhiều bộ nhớ riêng nhất (card rời của laptop), `device_id`
  = chỉ số `EnumAdapters1`. Phiên DirectML: không memory pattern, chạy tuần tự, một luồng gọi một lúc (`Mutex`).
- Thử card một lần cho mỗi card + driver + bản ORT (`<dữ liệu app>/card-do-hoa.json`): selfie multiclass trên card và trên CPU,
  lệch tương đối > 0,02 hoặc card chậm hơn CPU 1,5 lần thì không dùng card. Lỗi khi chạy trên card (driver reset, hết bộ nhớ):
  chạy lại trên CPU, model đó ở CPU luôn. App chết khi nạp ORT hoặc khi thử card (dấu `onnxruntime.dang-nap`,
  `card-do-hoa.dang-thu` còn lại) thì lần mở sau bỏ phần đó, bản app mới thử lại.
- `Use::Alone` (model chỉnh ảnh: u2net, MI-GAN, skin_gen, skin_det, selfie multiclass): card, không thì ORT trên CPU (nhanh
  3,5–8 lần tract, nạp nhanh 3–10 lần, lệch < 1e-3 tương đối), không thì tract. `Use::Shared` (model lọc ảnh chạy song song
  mỗi nhân một ảnh: YuNet, SFace, nét mặt, lưới mặt, dáng, NIMA, CLIP): card, không thì tract như cũ (ORT CPU + khoá không
  nhanh hơn tract song song). Giữ tract: mạng mắt 32 px, blendshapes (quá nhỏ), MobileNetV2 của `visual.rs` (lấy đầu ra giữa
  mạng, ORT chỉ trả đầu ra của đồ thị).
- DLL (`ort/`, tài nguyên bản cài): onnxruntime.dll (NuGet Microsoft.ML.OnnxRuntime.DirectML), DirectML.dll 1.15.4 (NuGet
  Microsoft.AI.DirectML; luôn nạp bản của app vì System32 có DirectML 1.0 cũ), Visual C++ runtime chép từ Visual Studio của
  máy build (chỉ nạp khi System32 thiếu một trong bốn file). Tắt telemetry của ORT.
- Cài đặt: mục «Card đồ hoạ» (`Global.no_gpu`, lệnh `gpu_info`, `gpu_set`), có hiệu lực khi mở lại app; `SVM_ORT_DIR` đổi thư mục.
- Kiểm thử: `core/tests/ort_engine.rs` (cần `RAWPICK_ORT_DIR`, so ORT với tract trên ảnh NASA); `.github/workflows/gpu-check.yml`
  chạy nó trên Windows của GitHub với `SVM_GPU_SOFTWARE=1`. Máy GitHub chỉ có card ảo WARP, và ONNX Runtime không cho DirectML
  chạy trên card ảo (C0262002, cố ý của Microsoft), nên bước đó chỉ thử nạp DLL và ORT trên CPU; DirectML trên card thật chưa thử được.
- Đo trong app (máy thử 4 nhân, không card): xem trước lần đầu có tách người + phông nền + AI da 13,5 s → 5,9 s; lưu 3 ảnh
  22,9 s → 8,3 s.
- Màu kiểu Camera Raw trên card (`core/src/gpu.rs`, shader `gpu.wgsl`, `wgpu` 31: DirectX 12 + FXC có sẵn trong Windows, Vulkan trên
  Linux, Metal trên Mac): `develop::apply`, `apply_colour`, `effects` gửi ảnh ≥ 1 MP (`gpu::MIN_PIXELS`: lưu ảnh, xem trước) lên card,
  ảnh nhỏ hơn (thumbnail, bảng LUT, đo màu) ở CPU. Cùng phép tính với `develop.rs` và cùng bảng sRGB của CPU (`develop::tables`), ánh
  sáng mờ sương (airlight) chọn trên CPU từ các mẫu card trả về, nên ảnh lưu bằng card giống bản CPU: thử trong app NEF, DNG, JPG
  12 MP đủ thanh màu, 99,99% giá trị điểm ảnh trùng, lệch trung bình 0,0001/255; vài điểm trong một triệu lệch hơn ở bước kéo màu về
  dải sRGB (tìm nhị phân 6 bước, CPU cũng nhảy bậc như vậy). Ảnh giữ dạng byte RGB (4 điểm trong 3 từ), 4 mặt phẳng f32 (≤ 20 B/điểm,
  ~480 MB ở 24 MP); quá giới hạn card thì CPU. Mỗi lúc một ảnh trên card (`Mutex`).
- Thử card một lần mỗi lần mở app (luồng riêng, chưa xong thì CPU): ảnh thử 1,5 MP đủ thanh trên card và CPU, lệch trung bình > 0,05/255
  hoặc > 0,1% giá trị lệch quá 2/255, hay card chậm hơn CPU thì không dùng. Không dùng card giả lập (WARP, llvmpipe) trừ khi
  `SVM_GPU_SOFTWARE`. Lỗi trên card thì ảnh đó làm lại bằng CPU; mất card thì mọi ảnh sau bằng CPU. Dấu `mau-card-do-hoa.dang-thu`
  khi app chết lúc thử card; dấu và kết quả thử của infer.rs gắn với bản build (`rawpick_core::BUILD` = `GITHUB_SHA`), bản mới thử lại.
- Cùng công tắc «Dùng card đồ hoạ cho AI và màu ảnh»; `gpu_info` trả thêm `colour` (`gpu::Status`). Kiểm thử `core/tests/gpu_colour.rs`
  (25 kiểu thanh × 2 ảnh, so với `develop::apply_on_cpu`), chạy bằng lavapipe trong ci.yml và WARP (DirectX 12) trong gpu-check.yml.
