# Đăng bài, affiliate, thu thập dữ liệu

Nhóm này cần mạng và chỉ dùng được trên chính máy chạy app (`http://127.0.0.1:…`). Hướng dẫn lấy khoá từng nền tảng nằm ngay trong trang **Kết nối tài khoản**.

> Phần gọi API mạng xã hội mới được kiểm tra với máy chủ giả, **chưa chạy với tài khoản thật**. Hãy đăng thử một bài riêng tư trước.

## Nền tảng

| Nền tảng | Đăng video | Bình luận đầu tiên | Lưu ý |
|---|---|---|---|
| YouTube | có | có | Project Google chưa được kiểm duyệt thì video bị khoá ở chế độ Riêng tư; chế độ Testing phải kết nối lại sau 7 ngày |
| Facebook Page | có (tối đa khoảng 1 GB) | có | Chỉ Trang, không đăng lên trang cá nhân |
| Instagram | Reels | có | Cần tài khoản chuyên nghiệp liên kết với Trang; link trong bình luận không bấm được |
| Threads | chỉ từ link video công khai, hoặc bài chữ | trả lời | Tối đa 500 ký tự; token hết hạn sau khoảng 60 ngày |
| TikTok, Shopee Video | không hỗ trợ | | |

## Lịch đăng
- App tự chạy lịch: **máy phải bật và app đang mở** vào giờ đăng.
- Trễ hơn 6 giờ: chuyển sang "Quá giờ", không tự đăng.
- App tắt giữa lúc đăng: bài chuyển sang lỗi và không tự đăng lại. Kiểm tra trên nền tảng trước khi bấm **Đăng ngay**.
- Video đã lên mà bình luận lỗi: nút **Gửi lại bình luận** không tải video lần nữa. App tắt giữa lúc gửi lại bình luận: lần mở sau app hỏi trước khi gửi lần nữa, vì bình luận có thể đã lên; kiểm tra trên nền tảng trước.

## Link affiliate
Hai kiểu mẫu:
- Thêm tham số: `tag=ma-cua-ban-20&sub={sub}`
- Link bọc ngoài: `https://mang.example/track?aff=123&url={url_enc}`

**Shopee**: nhập Affiliate ID (phần sau `utm_source=an_`), bấm **Thêm mẫu Shopee**. Định dạng `s.shopee.vn/an_redir` chưa được xác nhận bằng tài liệu chính thức cho Việt Nam: tạo một link, bấm thử và xem báo cáo click trước khi dùng.

Nút **Gắn vào bình luận của bài mới →** kèm sẵn câu công khai đây là link tiếp thị.

### Bình luận dưới bài (v1.8.0)
- Danh sách bài (`social/posts.json`) không tự xoá; mỗi bài có `link`, `remoteId`, và `added` cho bài thêm bằng link (app không tải lên).
- Bình luận theo link: YouTube nhận mọi dạng link video; Facebook/Instagram/Threads chỉ tìm trong khoảng 500 bài gần nhất của trang/tài khoản đã kết nối. App chỉ đọc chuỗi link, không tải link đó về.
- Bình luận mặc định lưu ở `social/comment.json` (chung + riêng từng nền tảng, ô riêng trống = dùng chung); chưa có trong bản sao lưu. Mỗi bài chỉ giữ bình luận gần nhất.
- API: `POST /api/social/posts/{id}/comment`, `POST /api/social/comment`, `GET/POST /api/social/comment-defaults`.
- Chưa từng thử với tài khoản thật: mọi kiểm tra dùng máy chủ giả.

## Thu thập dữ liệu
- Nhập link (tối đa 100 trang), tuỳ chọn đọc thêm trang cùng website (một lớp).
- Lấy tiêu đề, mô tả, giá, ảnh, chữ; xuất `.csv` (mở bằng Excel) và `.json`.
- Tuân theo `robots.txt`, 1 trang mỗi giây, không đăng nhập, không vượt chặn bot, không đọc địa chỉ nội bộ.
- Trang dựng bằng JavaScript (ví dụ Shopee) cho rất ít dữ liệu.
- Tick **Dùng AI bên thứ 3 xử lý kết quả** để xử lý từng trang theo skill và yêu cầu của bạn.
- **→ Bài mới** đưa tiêu đề, mô tả sang trang **Lịch đăng** và link sang trang **Link affiliate**.

Chỉ thu thập và đăng nội dung bạn được phép dùng.

## Dữ liệu lưu ở đâu
`data/social/` gồm `accounts.json` (token mã hoá bằng Data Protection của Windows, chép sang máy khác phải kết nối lại), `posts.json`, `affiliate.json`.
