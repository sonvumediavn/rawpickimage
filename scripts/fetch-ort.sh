#!/usr/bin/env bash
# Tải ONNX Runtime (Microsoft, MIT) vào ort/, xem ort/README.md. App chạy AI trên card đồ hoạ qua
# DirectML (mọi card DirectX 12: Intel, AMD, NVIDIA) hoặc trên CPU; thiếu thì chạy tract như cũ.
# Chạy tự động trong GitHub Actions; trên máy dev chạy tay một lần.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p ort
ORT=1.24.4
DML=1.15.4
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
PY=$(command -v python3 || command -v python)

sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# get URL FILE SHA256
get() {
  curl -fL --retry 4 --retry-delay 3 -o "$2" "$1"
  local s
  s=$(sha "$2")
  if [ "$s" != "$3" ]; then
    echo "sha256 của $(basename "$1") không khớp: $s (mong đợi $3)" >&2
    exit 1
  fi
}

# pick ZIP MEMBER DEST: một file trong gói .nupkg (zip)
pick() {
  "$PY" - "$1" "$2" "$3" <<'PY'
import shutil, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as z, z.open(sys.argv[2]) as src, open(sys.argv[3], "wb") as dst:
    shutil.copyfileobj(src, dst)
PY
}

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*)
    # Gói NuGet chính thức; sha256 đã đối chiếu với mã SHA512 NuGet công bố cho từng gói.
    get "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/$ORT/microsoft.ml.onnxruntime.directml.$ORT.nupkg" "$tmp/ort.zip" \
      57e9f11b73437bef7a309496135d4c1f96b1a8e9ddba60013fa27bfc1d788681
    get "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/$DML/microsoft.ai.directml.$DML.nupkg" "$tmp/dml.zip" \
      4e7cb7ddce8cf837a7a75dc029209b520ca0101470fcdf275c1f49736a3615b9
    pick "$tmp/ort.zip" runtimes/win-x64/native/onnxruntime.dll ort/onnxruntime.dll
    pick "$tmp/ort.zip" LICENSE ort/LICENSE-onnxruntime.txt
    pick "$tmp/ort.zip" ThirdPartyNotices.txt ort/ThirdPartyNotices-onnxruntime.txt
    pick "$tmp/dml.zip" bin/x64-win/DirectML.dll ort/DirectML.dll
    pick "$tmp/dml.zip" LICENSE.txt ort/LICENSE-DirectML.txt
    # Visual C++ runtime (được phép phân phối kèm app) từ Visual Studio của máy build.
    vswhere="/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"
    vs=$("$vswhere" -latest -products '*' -property installationPath | tr -d '\r')
    crt=$(ls -d "$(cygpath -u "$vs")"/VC/Redist/MSVC/*/x64/Microsoft.VC14*.CRT | sort -V | tail -1)
    for f in vcruntime140.dll vcruntime140_1.dll msvcp140.dll msvcp140_1.dll; do
      cp "$crt/$f" ort/
    done
    echo "ONNX Runtime $ORT (DirectML $DML) + Visual C++ runtime từ $crt"
    ;;
  Linux)
    get "https://github.com/microsoft/onnxruntime/releases/download/v$ORT/onnxruntime-linux-x64-$ORT.tgz" "$tmp/ort.tgz" \
      3a211fbea252c1e66290658f1b735b772056149f28321e71c308942cdb54b747
    tar -xzf "$tmp/ort.tgz" -C "$tmp"
    cp "$tmp/onnxruntime-linux-x64-$ORT/lib/libonnxruntime.so.$ORT" ort/libonnxruntime.so
    cp "$tmp/onnxruntime-linux-x64-$ORT/LICENSE" ort/LICENSE-onnxruntime.txt
    echo "ONNX Runtime $ORT (CPU)"
    ;;
  *)
    echo "Bỏ qua ONNX Runtime trên $(uname -s): AI chạy bằng tract"
    ;;
esac
ls -la ort
