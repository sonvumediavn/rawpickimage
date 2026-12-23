# ONNX Runtime

Bộ chạy model AI của app (Microsoft, giấy phép MIT), tải khi build bằng `scripts/fetch-ort.sh`, không lưu
trong git. App nạp lúc chạy, không link khi build; thiếu thư mục này thì mọi model chạy bằng tract (CPU)
như trước.

- Windows: `onnxruntime.dll` bản DirectML 1.24.4 (NuGet Microsoft.ML.OnnxRuntime.DirectML) và
  `DirectML.dll` 1.15.4 (NuGet Microsoft.AI.DirectML, giấy phép phân phối kèm app của Microsoft): chạy AI
  trên mọi card DirectX 12 (Intel, cả card liền trong CPU; AMD; NVIDIA). Kèm Visual C++ runtime
  (`msvcp140*.dll`, `vcruntime140*.dll`, chép từ Visual Studio của máy build) cho máy chưa cài.
- Linux (chỉ để thử khi phát triển): `libonnxruntime.so` 1.24.4 từ GitHub của onnxruntime, chạy CPU.
