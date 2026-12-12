# Mô hình AI

`face_detection_yunet_2023mar.onnx` (YuNet, giấy phép MIT, từ opencv_zoo) được tải tự động khi build
bằng `scripts/fetch-models.sh`, không lưu trong git. Ứng dụng vẫn chạy nếu thiếu file này, chỉ bỏ qua
tiêu chí «Người» (khuôn mặt, mắt nhắm).

`face_recognition_sface_2021dec.onnx` (SFace, Apache-2.0, opencv_zoo, 39 MB) cũng được tải tự động:
nhận ra từng người để tách các nhóm, các người lên sân khấu lần lượt. Thiếu file này thì app vẫn gom
ảnh theo hình và số người như trước.

`facial_expression_recognition_mobilefacenet_2022july.onnx` (MobileFaceNet FER, Apache-2.0, opencv_zoo,
5 MB) đọc nét mặt (cười, bình thường, ngạc nhiên, khó chịu, buồn…) của các khuôn mặt đủ lớn, dùng chung
cách căn mặt với SFace. AI học gu dùng thêm ba con số: mọi người cười nhiều hay ít, người có nét mặt khó
chịu nhất, nhân vật chính có cười không. Thiếu file thì app bỏ qua phần này.

`pose_estimation_mediapipe_2023mar.onnx` (MediaPipe Pose, Apache-2.0, opencv_zoo, 5,5 MB) đọc dáng người
của tối đa 3 người chính trong ảnh: khung cắt ngang khớp (đầu gối, cổ chân, cổ tay, khuỷu tay), tay che
mặt, tay đang diễn tả, khoanh tay, xoay người khỏi máy, hai người trao tay nhau. Tải tự động.

`nima_mobilenet_aesthetic.onnx` (NIMA MobileNet của idealo/image-quality-assessment, Apache-2.0, 13 MB) chấm
"đẹp tổng thể" của cả bức ảnh như số đông người xem (huấn luyện trên 250 000 ảnh AVA). File này được
chuyển từ Keras sang ONNX một lần và lưu thẳng trong git (không có bản ONNX công khai để tải).

`u2net_human_seg.onnx` (U²-Net tách người, Apache-2.0, bản của rembg, 176 MB) không nằm trong bản cài: tab «Chỉnh ảnh»
tải nó về thư mục dữ liệu của app lần đầu anh dùng «Tách nền / Làm mờ nền» (kiểm tra sha256). Có file này thì
«Làm trắng & sáng da» làm cả cổ, vai, tay; không có thì chỉ làm mặt và cổ.
`face_mesh_mediapipe.onnx` (lưới 478 điểm mặt) và `face_blendshapes_mediapipe.onnx` (52 số đo nét mặt) của MediaPipe
Face Landmarker (Google, Apache-2.0), đổi từ `face_landmarker.task` (float16, bản 1) bằng tf2onnx 1.17, opset 13,
có sẵn trong git. Dùng để thấy miệng đang nói dở hoặc méo và mắt nhìn xuống, khoảng 20 ms mỗi khuôn mặt.
Tab «Chỉnh ảnh» cũng dùng lưới này để khoanh đúng mắt, lông mày, môi, răng và viền mặt.
`selfie_multiclass_256x256.onnx`: MediaPipe Multi-class Selfie Segmenter (Google, Apache-2.0), đổi từ
`selfie_multiclass_256x256.tflite` (float32, bản latest) bằng tf2onnx 1.17, opset 13, có sẵn trong git
(sha256 b673fe4a…92414551b). Chia vùng quanh mỗi khuôn mặt thành nền, tóc, da người, da mặt, quần áo, phụ kiện;
tab «Chỉnh ảnh» dùng nó để chỉ làm mịn và làm sáng đúng chỗ da, không lan sang tóc, áo hay tường màu da.
`migan_512_places2.onnx`: MI-GAN 512 Places2 (Picsart AI Research, MIT cả mã lẫn trọng số), lấy bản TorchScript
`migan_traced.pt` của IOPaint (GitHub Sanster/models, md5 76eb3b1a…7a11b89c) đổi sang ONNX bằng torch 2.5.1, opset 13,
có sẵn trong git (sha256 7a6b4bba…9838db). Tab «Chỉnh ảnh» dùng nó để vẽ lại chỗ nốt ruồi, mụn đã xoá cho liền
với lỗ chân lông xung quanh (ô 512 × 512 ở đúng độ phân giải ảnh, khoảng 1 giây mỗi ô trên CPU).
`skin_gen.onnx` (27 MB) và `skin_det.onnx` (36 MB): mô hình làm da chân dung của ModelScope
`damo/cv_unet_skin-retouching` (Alibaba DAMO, giấy phép Apache License 2.0 ghi trên trang mô hình), lấy
`pytorch_model.pt` (mạng tạo lớp sáng tối) và `joint_20210926.pth` (mạng tìm mụn, vết thâm) đổi sang ONNX bằng
job GitHub `skin-models.yml` (torch 2.5.1, opset 13, trọng số lưu float16 rồi đổi lại float32 khi nạp; báo cáo,
sha256 và ảnh đối chiếu ở `scripts/skin-models/out/`). Thanh «AI làm đều da» dùng mạng thứ nhất trên ô vuông
1,5 lần khung mặt thu về 512 × 512; «Khử khuyết điểm» dùng thêm mạng thứ hai (768 × 768) để thấy cả vết đỏ, mụn
mờ; chỗ tìm được vẫn do MI-GAN vẽ lại. Mạng vẽ lại riêng của gói này (144 MB) không đưa vào app.
`clip_vit_b32_visual.onnx` (CLIP ViT-B/32 của OpenAI, giấy phép MIT, 176 MB, trọng số float16) không nằm trong bản cài:
app tự tải một lần từ GitHub Release `clip-vit-b32-v1` của dự án vào thư mục dữ liệu (kiểm tra sha256), rồi dùng cho
mọi lần phân tích; show đã phân tích trước đó lấy vector CLIP từ ảnh thu nhỏ, không phải phân tích lại. Job
`clip-model.yml` đổi mô hình (báo cáo ở `scripts/clip-model/out/`). `clip_vit_b32_extra.json` (trong git, đóng thẳng vào
app) giữ đầu chấm đẹp LAION aesthetic predictor v1 cho ViT-B/32 (LAION-AI, MIT) và vector chữ của các câu mô tả cảnh
sự kiện. CLIP giúp: AI học gu theo hình (giống ảnh anh hay chọn/bỏ), chấm đẹp tổng thể (trung bình với NIMA), nhận
cảnh (phát biểu, trao giải, tập thể…) khi chắc từ 60 %.
