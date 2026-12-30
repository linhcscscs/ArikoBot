# Tài liệu Ariko Bot

| Tài liệu | Dành cho | Nội dung |
|---|---|---|
| [Cài đặt và build](cai-dat-va-build.md) | người dùng, người phát triển | Bộ cài, chạy từ mã nguồn, script build, phát hành |
| [Hướng dẫn sử dụng](huong-dan-su-dung.md) | người dùng | Từng tab trên giao diện |
| [Đăng bài, affiliate, thu thập dữ liệu](dang-bai-va-du-lieu.md) | người dùng | Kết nối mạng xã hội, lịch đăng, link affiliate, crawl |
| [AI bên thứ 3 và skill](ai-va-skill.md) | người dùng | Cấu hình AI, gói skill, chợ skill |
| [Skill thiết kế cho Claude Code](skill-thiet-ke.md) | người phát triển | Các skill design đã cài, nguồn, cách cài lại |
| [Việc còn lại](handover.md) | người phát triển | Việc đang mở (cửa sổ Rust, bot, thư viện, kiểm thử chưa chạy), lệnh build Rust, việc của chủ dự án |
| [Kiến trúc](kien-truc.md) | người phát triển | Thành phần, thư mục, luồng xử lý, dữ liệu |
| [API](api.md) | người phát triển | Các endpoint HTTP, tham số dòng lệnh, cấu hình |
| [Thiết kế 2.0](ke-hoach-2.0.md) | chủ dự án | Vì sao 2.0, chức năng theo sáu cha và nền tảng, chuyển dữ liệu 1.x, quyết định đã chốt, danh sách "không làm" |
| [Kế hoạch 2.1](ke-hoach-2.1.md) | chủ dự án, người phát triển | F1 YouTube hẹn giờ + highlight, F2 engine VieNeu Rust, F3 dựng video từ mẫu HTML, F4 phân tích video tham khảo |
| [Ghi chú phát hành](patch-notes.md) | người dùng, người phát triển | Thay đổi theo từng phiên bản |
| [Đặc tả trang GPUI](specs/) | người phát triển | Một tệp cho mỗi đợt port sang cửa sổ Rust |
| [Thiết kế: mascot](design/mascot.md), [chuyển động](design/mascot-motions.md) | người phát triển | Các lớp của hình Aries Neko, bảng màu, 18 chuyển động |
| [Đặc tả giao diện UI v2 (đã chốt)](specs/ui-v2/README.md) | chủ dự án, người phát triển | Nguồn chân lý UI v2: design system 3 lớp, 6 theme, Anime Studio, luồng tương tác, rule code và skill `ariko-ui-v2` |
| [Thiết kế: giao diện mới](design/ui-plan.md) | chủ dự án, người phát triển | Kế hoạch 10 giai đoạn cũ; bản mẫu [A](design/ui-mockup-a.html), [B](design/ui-mockup-b.html), [C](design/ui-mockup-c.html) ([ghi chú](design/ui-mockup-c.md)), và **[UI v2 đã chốt](design/ui-mockup-v2.html)** |
| [So sánh thư viện](research/libraries.md) | chủ dự án | Thư viện đang dùng, phương án thay thế, giữ hay đổi |

Nguyên tắc: mọi chức năng xử lý đều chạy trên máy theo mặc định. Dịch vụ ngoài chỉ để cải thiện thêm, trừ những chức năng bản chất phải ra mạng (đăng mạng xã hội, đọc trang web, tải model và giọng lần đầu).
