# Ariko Bot

Ứng dụng chạy trực tiếp trên máy Windows để dịch video, dịch ảnh/truyện tranh, lồng tiếng, tạo và đổi giọng, cắt clip ngắn và tự động hoá đăng bài. Mọi bước xử lý cốt lõi đều chạy cục bộ theo mặc định — bạn không cần cài thêm Python hay .NET, và không bắt buộc tạo tài khoản đám mây.

## Cài đặt nhanh (Windows)

Chọn 1 trong 2 bản cài đặt (dùng chung dữ liệu và cài đặt):

- **Bản Chuẩn (Electron):** tải [ArikoBot-WebSetup.exe](https://github.com/linhcscscs/ArikoBot/raw/installer/ArikoBot-WebSetup.exe) — đầy đủ giao diện web & cửa sổ Electron.
- **Bản Rust Native (gọn nhẹ):** tải [ArikoBot-Rust-Setup.exe](https://github.com/linhcscscs/ArikoBot/raw/installer/ArikoBot-Rust-Setup.exe) — dùng cửa sổ Rust GPUI (`ui-native.exe`) + quay/chụp màn hình cục bộ (`capture.exe`), bỏ qua Electron để nhẹ máy hơn.
- Hoặc tải trọn gói thủ công tại trang [Releases](https://github.com/linhcscscs/ArikoBot/releases).

Sau khi tải:
1. Chạy trình cài đặt, chọn thư mục lưu ứng dụng, thư mục xuất và thư mục nhập (nhấn Enter để giữ mặc định).
2. Mở **Ariko Bot** (cửa sổ riêng / Rust Native) hoặc **Ariko Bot (Web)** (trình duyệt tại `http://127.0.0.1:5000`).

Lần đầu dùng từng ngôn ngữ, ứng dụng tự tải model nhỏ cần thiết. Các thành phần nặng như **GPU NVIDIA**, **đọc chữ trên hình (OCR)**, **đọc truyện (manga)**, **tách nhạc nền**, **LaMa**, **XTTS** và **VieNeu** là phần tải thêm — chỉ tải khi bạn mở tính năng cần tới.

## Tính năng chính

### Dịch video & phụ đề
- Nhận dạng giọng nói và dịch offline giữa **30 ngôn ngữ**.
- **Xem & sửa phụ đề trước khi xuất** ngay kèm khung xem trước video, xuất định dạng `.srt`, `.vtt`, `.ass`, `.txt` và bản song ngữ.
- Tuỳ chỉnh kiểu chữ phụ đề (phông chữ, cỡ chữ, màu, vị trí, nền hộp) và **dịch chữ hiển thị trên video** (xoá chữ cũ rồi viết lại hoặc phủ hộp cùng màu nền).
- Hỗ trợ chế độ bỏ dấu cho phụ đề và chữ trên video (giọng lồng tiếng vẫn đọc bản có dấu).

### Lồng tiếng, tạo giọng & đổi giọng
- Nhiều lựa chọn giọng đọc: **Windows SAPI**, **Piper** (có sẵn thư viện giọng tải về), **XTTS-v2**, và **VieNeu-TTS** cho tiếng Việt.
- **Đọc kịch bản nhiều vai** kèm sắc thái cảm xúc (vui, buồn, giận, thì thầm, sợ, ngạc nhiên, hét, mệt, nghiêm…).
- **Tách nhiều người nói** trong video và gán mỗi người một giọng riêng.
- **Tạo giọng** từ video hoặc mẫu âm thanh của bạn (lọc ồn, tuỳ chọn tách nhạc nền).
- **Đổi giọng trực tiếp** hoặc đổi giọng cho file âm thanh/video, kèm bảng âm thanh và phím tắt.

### Dịch ảnh & truyện tranh
- Hỗ trợ ảnh lẻ, thư mục, `.zip` và `.cbz`.
- Tự phát hiện vùng chữ, đọc chữ theo ngôn ngữ, dịch, xoá chữ cũ và chèn bản dịch vào khung thoại.
- Sửa lại lời thoại hoặc vùng chữ đã dịch và xuất lại ngay **mà không cần dịch lại từ đầu**.

### Sản xuất nội dung & tự động hoá
- **Tải video** từ liên kết hoặc file trên máy; **cắt clip ngắn 9:16** trọn câu kèm gợi ý đoạn nổi bật và tạo **ảnh bìa**.
- **Soạn video** từ mẫu HTML và **phân tích video tham khảo** để dựng lại bố cục tương tự.
- **Workflow kéo-thả**: tự chạy theo lịch, webhook hoặc khi có file mới trong thư mục theo dõi; hỗ trợ **theo dõi kênh**.
- **Đăng bài & affiliate**: hẹn giờ đăng mạng xã hội (kể cả YouTube), lịch nội dung, sổ sản phẩm, video sản phẩm, trang link (link in bio), sổ thu chi và nhập/xuất **Excel (`.xlsx`)**.

## Quyền riêng tư & chạy cục bộ

- **Mặc định không gửi dữ liệu ra ngoài:** nhận dạng giọng nói, dịch, đọc chữ, lồng tiếng, tạo giọng và đổi giọng đều chạy trên máy bạn.
- **AI bên ngoài hoàn toàn tuỳ chọn** (mặc định tắt): ứng dụng ghi rõ dữ liệu nào sẽ được gửi ở từng bước, và bạn có thể dùng AI chạy cục bộ qua địa chỉ tương thích OpenAI (ví dụ Ollama).
- **Không đọc cookie trình duyệt, không vượt DRM.** Các thao tác nhạy cảm từ trợ lý tự động chỉ chạy khi bạn bấm xác nhận.

## Tài liệu

- [Hướng dẫn sử dụng từng tab](docs/huong-dan-su-dung.md)
- [Đăng bài, affiliate và thu thập dữ liệu](docs/dang-bai-va-du-lieu.md)
- [Cấu hình AI bên thứ 3 và skill](docs/ai-va-skill.md)
- [Cài đặt nâng cao và chạy từ mã nguồn](docs/cai-dat-va-build.md)
- [Ghi chú phát hành](docs/patch-notes.md)
- [Tài liệu kỹ thuật (kiến trúc, API)](docs/README.md)

## Giấy phép thành phần đi kèm / tải thêm

- **FriBiDi 1.0.16** (`LGPL-2.1+`): hỗ trợ nối chữ và đảo chiều cho các hệ chữ Ả Rập, Ba Tư, Do Thái, Hindi, Thái (xem `third_party/fribidi/`).
- **VieNeu-TTS** (`Apache-2.0`): nhân bản giọng tiếng Việt (phần tải thêm).
- **XTTS-v2** (`MPL-2.0` / `Coqui CPML`, phi thương mại): nhân bản giọng đa ngôn ngữ (phần tải thêm).
- **Gói ngôn ngữ Argos**: tải từ chỉ mục Argos Open Tech khi dùng lần đầu.
