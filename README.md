# Cài đặt VideoTranslator (Windows 10/11, 64-bit)

## Cách cài

1. Tải **[VideoTranslator-WebSetup.exe](https://github.com/linhcscscs/VideoTranslator/raw/installer/VideoTranslator-WebSetup.exe)** (vài chục KB).
2. Chạy file. Windows SmartScreen có thể cảnh báo vì file chưa được ký số: chọn **More info → Run anyway**.
3. Chờ tải (khoảng 800 MB; máy có card NVIDIA tải thêm gói GPU khoảng 1,4 GB), chọn thư mục cài, xong. Không cần cài Python hay .NET.

Chương trình luôn lấy bản phát hành mới nhất, kiểm tra SHA-256 từng file trước khi cài và xoá file tải tạm sau khi cài xong. Nếu mất mạng giữa chừng, chạy lại: phần đã tải đúng được dùng lại.

## Lưu ý về file này

Repo riêng tư nên lúc bắt đầu cài, chương trình hỏi GitHub token chỉ đọc (quyền Contents = Read-only). Token được lưu mã hoá trên máy bạn và app dùng lại để cập nhật. File exe không chứa sẵn token.

## Cài im lặng

```bat
VideoTranslator-WebSetup.exe /S /D=D:\VideoTranslator /EXPORT=D:\Out /IMPORT=D:\In
```

## Không dùng được WebSetup?

Vào [Releases](https://github.com/linhcscscs/VideoTranslator/releases/latest), tải `VideoTranslator-Setup.exe` và `release.json`, mọi file `app.zip.*`, `ui.zip.*`, `runtime.zip.*` của bản mới nhất (thêm `desktop.zip.*`, `gpu.zip.*` nếu cần) vào cùng một thư mục rồi chạy `VideoTranslator-Setup.exe`.
