# AI bên thứ 3 và skill

Mặc định tắt. Bật ở **Hệ thống → Dịch & xuất file**: chọn Anthropic hoặc OpenAI/tương thích, model, base URL, API key. Ollama chạy trên máy: chọn OpenAI/tương thích, base URL `http://localhost:11434/v1`.

- Chỉ **văn bản** được gửi đi, không gửi video hay ảnh.
- API key chỉ nằm trong bộ nhớ của trang, tải lại trang phải nhập lại.
- Có thể tốn phí theo tài khoản của bạn.

## AI được dùng ở đâu
| Vị trí | Việc | Skill mặc định theo |
|---|---|---|
| Tab Video | trau chuốt phụ đề sau khi dịch thô | Biên dịch phụ đề |
| Node Agent AI trong Workflow | làm theo lệnh của bạn | Bước agent trong workflow |
| Thu thập dữ liệu | xử lý từng trang | Xử lý dữ liệu thu thập |

Ảnh và video dùng thêm bước viết lại bản dịch thô khi đã chọn nhà cung cấp; rút gọn câu lồng tiếng là tuỳ chọn riêng. Hai việc này không dùng skill.

## Skill
Skill là một đoạn hướng dẫn gửi kèm cho AI (tối đa 8000 ký tự).
- **AI → Skill AI**: chọn skill mặc định cho từng vị trí, thêm, sửa, xoá, nhập/xuất `.json`. Ở mỗi chỗ dùng AI bạn vẫn chọn tay được.
- **AI → Chợ skill**: đọc `SKILL.md` từ kho công khai của Anthropic, OpenAI, Google Gemini, Microsoft, Hugging Face. Xem toàn văn, rồi đưa vào khung sửa để lưu.
  - Script và công cụ đi kèm skill không được tải và không chạy.
  - Giấy phép khác nhau theo từng skill: xem ở trang nguồn.
  - GitHub cho khoảng 60 lần hỏi mỗi giờ khi không đăng nhập.

Đọc kỹ skill lấy từ người khác trước khi dùng: AI sẽ làm theo nội dung trong đó.
