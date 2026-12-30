# Cài đặt Ariko Bot (Windows 10/11, 64-bit)

## Chọn bản cài đặt

1. **Bản Chuẩn (Electron):** tải **[ArikoBot-WebSetup.exe](https://github.com/linhcscscs/ArikoBot/raw/installer/ArikoBot-WebSetup.exe)** (~150 KB) — đầy đủ giao diện web & cửa sổ Electron.
2. **Bản Rust Native (gọn nhẹ, khuyến nghị):** tải **[ArikoBot-Rust-Setup.exe](https://github.com/linhcscscs/ArikoBot/raw/installer/ArikoBot-Rust-Setup.exe)** (~150 KB) — dùng cửa sổ Rust GPUI (`ui-native.exe`) + quay/chụp màn hình cục bộ (`capture.exe`), bỏ qua Electron để nhẹ máy hơn.

Chạy file vừa tải (nếu Windows SmartScreen cảnh báo do file chưa ký số: chọn **More info → Run anyway**), chọn thư mục cài và chờ tải xong. Không cần cài Python hay .NET.

Chương trình luôn lấy bản phát hành mới nhất, kiểm tra SHA-256 từng file trước khi cài và xoá file tải tạm sau khi cài xong. Nếu mất mạng giữa chừng, chạy lại: phần đã tải đúng được dùng lại.

## Cài im lặng

```bat
ArikoBot-WebSetup.exe /S /D=D:\ArikoBot /EXPORT=D:\Out /IMPORT=D:\In
ArikoBot-Rust-Setup.exe /S /D=D:\ArikoBot /EXPORT=D:\Out /IMPORT=D:\In
```

## Không dùng được WebSetup?

Vào [Releases](https://github.com/linhcscscs/ArikoBot/releases/latest), tải `ArikoBot-Setup.exe`, `release.json`, mọi file `app.zip.*`, `ui.zip.*`, `runtime.zip.*`, `rust.zip.*` (thêm `desktop.zip.*`, `native.zip.*`, `capture.zip.*`, `voice.zip.*`, `gpu.zip.*` nếu cần) vào cùng một thư mục rồi chạy `ArikoBot-Setup.exe`.
