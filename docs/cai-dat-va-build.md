# Cài đặt và build

## 1. Dùng bộ cài (không cần cài gì thêm)

**Cách nhanh:**
- **Bản Chuẩn (Electron):** tải [ArikoBot-WebSetup.exe](https://github.com/linhcscscs/ArikoBot/raw/installer/ArikoBot-WebSetup.exe) (nhánh `installer`).
- **Bản Rust Native (GPUI + WGC Capture, nhẹ hơn, không cần Electron):** tải [ArikoBot-Rust-Setup.exe](https://github.com/linhcscscs/ArikoBot/raw/installer/ArikoBot-Rust-Setup.exe) (tự cài `rust + native + capture` và truyền `/RUST`).

Cả hai bản đều tải bản phát hành mới nhất, kiểm tra SHA-256 từng file rồi cài. Repo riêng tư nên lúc bắt đầu cài nó hỏi GitHub token chỉ đọc (quyền Contents = Read-only); token được lưu mã hoá trên máy (`%LOCALAPPDATA%\VideoTranslator\github.key`), app dùng lại để cập nhật. Chương trình không chứa sẵn token nào.

**Cách thủ công:**

1. Mở trang [Releases](https://github.com/linhcscscs/ArikoBot/releases) (repo riêng tư: cần tài khoản có quyền).
2. Tải **tất cả** file của một bản phát hành vào cùng một thư mục: `ArikoBot-Setup.exe`, `release.json`, các file `app.zip.*`, `ui.zip.*`, `runtime.zip.*` (thêm `desktop.zip.*`, `gpu.zip.*` nếu cần).
3. Chạy `ArikoBot-Setup.exe`, chọn thư mục cài, xuất, nhập (Enter = mặc định).
   - Bộ cài là cửa sổ: chọn thư mục, cấu hình (**Chuẩn (Electron)** / **Rust Native** / **Trình duyệt**) và thành phần. `desktop.zip.001…` bỏ bằng `/NODESKTOP`; bật cấu hình Rust Native bằng `/RUST` (hoặc `/EDITION=rust`).
   - Bắt buộc: `release.json` và các file `app.zip.*`, `ui.zip.*`, `runtime.zip.*`, `rust.zip.*`.
   - Tuỳ chọn: `desktop.zip.*` (Electron), `native.zip.*` (cửa sổ Rust GPUI), `capture.zip.*` (quay/chụp màn hình WGC), `voice.zip.*` (đổi giọng), và `gpu.zip.*` (card NVIDIA). Trình tải web chỉ tải gói GPU khi được chọn (`/GPU`). Muốn thêm sau: đặt các file đó cạnh bộ cài và chạy lại, hoặc thêm trong **Hệ thống → Máy & dữ liệu → Thành phần**.
   - Cài im lặng: `ArikoBot-Setup.exe /S /D=D:\VT /EXPORT=D:\Out /IMPORT=D:\In`
   - Mã thoát (khi chạy `/S`): `0` đã cài; `1` thư mục đưa vào không hợp lệ, chưa đổi gì; `2` chưa cài, nhưng bản trên ổ là một bản nguyên vẹn (bản cũ đã được trả lại, hoặc chưa đổi gì, hoặc đang có một bộ cài khác chạy); `3` chưa cài và chưa trả lại được nguyên bản cũ: câu báo nói cần đổi tên gì hoặc chạy lại.
   - Chỉ một bộ cài chạy một lúc; bộ cài thứ hai dừng ngay, không đổi gì.
4. Chọn một trong hai lối tắt (dùng chung dữ liệu):
   - **Ariko Bot**: cửa sổ riêng (Electron), không hiện cửa sổ lệnh. Đóng cửa sổ là dừng cả máy chủ, kể cả lịch đăng và thư mục theo dõi.
   - **Ariko Bot (Web)**: `VideoTranslator.exe`, trình duyệt tự mở `http://127.0.0.1:5000`.

   Thiết lập lưu trong trình duyệt (preset, kiểu phụ đề, tab đã ẩn) không chia sẻ giữa hai bản. Nếu thư mục cài đã có file không phải của Ariko Bot, bộ cài cài vào thư mục con `VideoTranslator`; thư mục con đó cũng có file lạ thì bộ cài dừng. Bộ cài không bao giờ đổi tên hay xoá file trong thư mục không phải của app.

Bộ cài chỉ có phần lõi, không có torch; thư viện PyTorch dùng chung (`torch`), LaMa (`lama`), XTTS (`xtts`), VieNeu-TTS (`vieneu`), đọc chữ trên hình (`ocr`), đọc truyện (`manga`), tách nhạc nền (`separate`) và Deno cho YouTube (`youtube`, vào `data/tools/deno.exe`) là phần tải thêm: trang cần phần nào thì hiện cổng tải (cả bản web và cửa sổ Rust). Từ 2.0, một phần (kèm phần nó cần) xuất được thành gói ngoại tuyến `.zip` để cài trên máy không mạng (`tests/offline_test.js` dựng và cài một gói trên cùng máy; test này không nằm trong `tools/build-all.ps1` vì nó hỏi PyPI, phải chạy tay, và không được chạy cho bản 2.0.0); chưa thử mang gói sang máy thứ hai, và phần GPU, XTTS, YouTube có thể không đóng gói được (chưa thử).

Lần đầu dùng mỗi ngôn ngữ, app tải model (Whisper, gói ngôn ngữ Argos; EasyOCR sau khi đã tải phần `ocr`). Muốn dùng khi không có mạng: **Hệ thống → Dịch & xuất file → Tải sẵn model**.

Gỡ cài đặt: `Uninstall.exe` trong thư mục cài, hoặc mục Ứng dụng của Windows. Chỉ xoá những gì bộ cài đã tạo; `data/`, `exports/`, giọng và model được giữ trừ khi bạn chọn xoá. Gỡ im lặng: `Uninstall.exe /S` (thêm `/PURGE` để xoá dữ liệu). Gỡ mà giữ dữ liệu thì bộ gỡ để lại file `VideoTranslator.kept`; cài lại vào thư mục đó thì bộ cài dùng lại đúng thư mục và dữ liệu cũ. Bộ gỡ chỉ đóng các chương trình của app; một bước lỗi thì chạy lại được.

File exe chưa ký số nên phần mềm diệt virus có thể nhận diện nhầm (đã gặp với `Uninstall.exe` khi chạy thử). Nếu bị chặn: báo nhầm cho hãng diệt virus, hoặc thêm ngoại lệ.

## 2. Chạy từ mã nguồn

Cần: Windows, Python 3.11 trở lên, .NET SDK 10, Rust (cài bằng [rustup](https://rustup.rs); `rust/rust-toolchain.toml` chọn bản GNU nên không cần Visual C++ Build Tools), Node 20.19 trở lên (chỉ để build giao diện). Phần đổi giọng (`rust/voice`) và quay màn hình (`rust/capture`) cần thêm MinGW: `winget install BrechtSanders.WinLibs.POSIX.UCRT`; build riêng bằng `tools/build-voice.ps1 [-Test]` và `tools/build-capture.ps1 [-Test]`. Tạo cả 2 bộ cài web bằng `tools/make-web-setup.ps1 -Edition all` (`standard` | `rust` | `all`).

```powershell
git clone https://github.com/linhcscscs/ArikoBot
cd ArikoBot
powershell -ExecutionPolicy Bypass -File tools/build-all.ps1
dotnet run --project ArikoBot.Web      # http://localhost:5000
```

Đo baseline tốc độ của lõi Rust dùng chung (`rust/vtcore`): `cargo test --release` trong `rust/` in thời gian từng hàm (test `perf_baseline`, ngưỡng rộng ~10x để chỉ bắt regression thô).

### `tools/build-all.ps1`

Mặc định: tạo `.venv`, cài thư viện Python, build giao diện React, build ASP.NET và bộ cài (.NET), chạy test (Python, Rust qua `cargo test` trong `rust/`, phần đổi giọng, các bài test JS và e2e). Chạy được với Node 20.19 trở lên. Không nằm trong script: `tests/offline_test.js` (hỏi PyPI, chạy tay; không được chạy cho bản 2.0.0), unit test của cửa sổ Rust (`cargo test` trong `ui-native`, chạy riêng). `tests/prefs_test.js` không được script nào chạy và không ai chạy trong bản này.

| Tham số | Làm thêm |
|---|---|
| `-SkipTests` | bỏ qua test |
| `-UiTest` | bấm thử giao diện bằng Edge chạy ngầm (`ui_smoke`), rồi chạy thêm 11 test giao diện (`ui_pages_test`, `ui_names_test`, `ui_keys_test`, `ui_tabs_test`, `ui_translate_share_test`, `ui_excel_test`, `ui_layout_test`, `ui_behaviour_test`, `ui_contracts_test`, `ui_glue_test`, `ui_post_test`) và hai test cửa sổ desktop (`desktop_smoke`, `desktop_join_test`, cần cài Electron) |
| `-Graph` | cài Graphify vào `.tools/graphify` và tạo lại đồ thị mã nguồn |
| `-Package` | xuất bản chương trình đóng gói (`tools/build.ps1`) |
| `-Installer` | tạo bộ cài (`tools/make-installer.ps1`, khoảng 20 phút) |

Mạng có kiểm tra HTTPS: script dùng kho chứng chỉ của Windows cho cả pip và npm, không tắt xác minh chứng chỉ. Với npm, script đặt `NODE_OPTIONS=--use-system-ca` chỉ khi bản Node đang chạy nhận cờ này (Node 24 nhận, Node 22.14 không nhận); không nhận thì bỏ cờ, npm dùng chứng chỉ có sẵn của Node.

**Chữ Ả Rập, Do Thái, Hindi, Thái trên ảnh (RAQM).** Pillow chỉ nối chữ và đảo chiều khi tìm thấy `libfribidi-0.dll` (FriBiDi 1.0.16, LGPL-2.1, không sửa, có thể thay bằng bản khác). File nằm ở `third_party/fribidi/` (xem `NOTICE.txt` ở đó); `make-installer.ps1` chép nó cạnh `python.exe` trong bản cài. Khi chạy từ mã nguồn, thêm thư mục đó vào `PATH` trước khi mở app hoặc chạy test (không cần chép file):

```powershell
$env:PATH = "$PWD\third_party\fribidi;$env:PATH"
.venv\Scripts\python.exe -c "from PIL import features; print(features.check('raqm'))"   # True
```

Không có DLL thì app vẫn chạy và vẽ chữ như bản cũ; `tests/test_text_shaping.py` bỏ qua các ca cần RAQM. Đặt DLL cạnh `_imagingft.pyd` hoặc dùng `os.add_dll_directory` thì không có tác dụng.

**Cấu hình tải link** (`appsettings` hoặc biến môi trường, khoá `VideoTranslator:Download:*`):

| Khoá | Mặc định | Tác dụng |
|---|---|---|
| `VideoTranslator:Download:MaxMb` | `4000` | giới hạn dung lượng một lần tải link (MB); vượt thì từ chối và xoá file dở |
| `VideoTranslator:Download:AllowPrivate` | tắt | `true` cho phép link trỏ về máy này hoặc mạng nội bộ; chỉ dùng cho test với máy chủ giả, không bật khi dùng thật |

## 3. Các bản đóng gói và phát hành

| Lệnh | Kết quả |
|---|---|
| `tools/build.ps1` | thư mục chương trình `dist/VideoTranslator` (nếu có sẵn thư mục anh em `../VideoTranslator-build` thì script ghi vào đó; nhánh `build` đã xoá nên bình thường không có, đừng tạo lại thư mục này kẻo kết quả đi chỗ khác). Máy chạy cần Python 3.10+ |
| `tools/make-installer.ps1 [-Version vX.Y.Z]` | bộ cài kèm Python riêng (ra `../VideoTranslator-installer` hoặc `dist/installer`). Không có `-Version` thì là bản thử `dev` |
| `tools/publish-release.ps1 -Tag vX.Y.Z` | tạo GitHub Release từ các file trên (cần `gh auth login`) |

`make-installer.ps1` làm và kiểm những việc sau; bước nào sai thì dừng, không ra bộ cài:

- Bản phát hành (có `-Version`): build lại giao diện từ `frontend/src`. Script đặt `NODE_OPTIONS=--use-system-ca` chỉ khi bản Node đang chạy nhận cờ đó (Node 24 nhận; Node 22.14 không nhận thì script bỏ cờ). Nếu thư mục build (`ArikoBot.Web/wwwroot`, `arikobot/web`) khác với bản đã commit thì dừng: commit nó rồi chạy lại.
- Cửa sổ Rust (`ui-native.exe`) cần `.tools/winsdk/x64/fxc.exe` (và MinGW). Bản phát hành kiểm fxc ngay từ đầu, trước phần build dài, và dừng nếu thiếu, vì máy người dùng sẽ còn `ui-native.exe` cũ của 1.8 chạy với server mới. Bản `dev` thiếu fxc thì chỉ cảnh báo và bỏ cửa sổ Rust; `THIRD-PARTY-RUST.txt` khi đó không liệt kê các crate của cửa sổ này.
- Ghi `THIRD-PARTY-RUST.txt` vào gói: danh sách crate Rust nằm trong `vtcore.dll`, `voice.exe`, `ui-native.exe` kèm giấy phép, đọc từ `cargo metadata --offline` và file giấy phép của từng crate.
- Gỡ các phần tải thêm (và torch, argostranslate, stanza, spaCy) khỏi runtime. Dừng nếu `Modules.cs` chưa ghim `torch==` cho các phần cần torch.
- Chỉ để một bản OpenCV (`opencv-python-headless` theo `requirements.lock`), rồi kiểm `cv2` import được.
- Kiểm phần lõi import được khi không có phần tải thêm nào (ctranslate2, rapidocr, faster_whisper, yt_dlp, piper_tts, `arikobot.cli`…) và torch không còn trong lõi; rồi chạy `pip check` (thiếu hoặc xung đột thư viện thì dừng).
- Kiểm `libfribidi-0.dll` đúng mã băm trong `NOTICE.txt` và chữ RAQM bật được.
- Python đi kèm không mang `__pycache__`, file lệnh `Scripts\arikobot.exe` hay `direct_url.json` (các file này chứa đường dẫn của máy dựng).

`publish-release.ps1` chỉ tạo Release khi:

- `release.json` mang đúng phiên bản của `-Tag`, `ArikoBot-Setup.exe` mới hơn `release.json` (exe cũ hơn nghĩa là lần chạy `make-installer.ps1` dừng giữa chừng), và dung lượng từng module khớp `release.json`.
- Cây mã sạch (không có thay đổi chưa commit), HEAD đã có trên remote (đã push).
- Tag (nếu đã có, ở máy hoặc trên remote) trỏ đúng HEAD. Chưa có tag thì GitHub tạo tag trên chính HEAD.

**Câu tiếng Việt do máy chủ, Python hay `rust/` nói ra**: ai thêm hoặc sửa một câu như vậy phải chạy `node tools/i18n_keys.mjs --said` để tạo lại `frontend/src/i18n/said.json`; file này cũ thì `i18n_test` báo lỗi.

Trước khi phát hành: chạy `build-all.ps1 -UiTest`, rồi cài thử bộ cài vào một thư mục trống.

## Những gì phải giữ nguyên giữa các bản (hợp đồng cập nhật)

Bản đã cài trên máy người dùng chỉ phụ thuộc những điều sau; giao diện, API, thư viện và cả bộ cài (tải mới theo mỗi bản) đổi thoải mái.

- Địa chỉ repo GitHub và token đọc được repo đó (người dùng nhập lúc cài; lưu mã hoá ở `%LOCALAPPDATA%\VideoTranslator\github.key`).
- `release.json`: `format`, `version`, `modules.<tên>.{hash,size,files,optional}`. Đổi không tương thích thì tăng `format`, bản cũ sẽ báo cài lại.
- Tên file: `release.json`, `ArikoBot-Setup.exe`, `<tên module chữ thường>.zip.NNN`.
- Bộ cài mới phải nhận `/UPDATE /D= /WAIT= /RELAUNCH=` và đọc được `installed.json` cũ.
- Thư mục `data/` (thiết lập, lịch đăng…) phải đọc được bởi bản mới.

Trình tải web (`ArikoBot-WebSetup.exe`) coi mọi module trừ `desktop`, `gpu` là bắt buộc. Nếu một bản phát hành làm hỏng chính phần cập nhật thì chỉ còn cách cài lại.
