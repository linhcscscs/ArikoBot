# Hướng dẫn sử dụng

Dải bên trái có sáu mục: **Trang chủ** (Tổng quan, Công việc, Hướng dẫn), **Dịch** (Video, Tải video, Cắt clip ngắn, Ảnh bìa; Dịch ảnh; Dịch màn hình, Dịch giọng nói), **Giọng** (Thư viện giọng, Tạo giọng, Đọc kịch bản; Đổi giọng trực tiếp, Âm thanh và phím tắt), **Tự động & AI** (Workflow, Soạn video, Phân tích video, Thư mục theo dõi, Theo dõi kênh; Agent, Skill), **Đăng bài** (Lịch đăng, Lịch nội dung, Kết nối tài khoản, Số liệu bài đăng; nhóm Affiliate: Sổ sản phẩm, Link affiliate, Video sản phẩm, Trang link, Thu thập dữ liệu, Sổ thu chi), và **Hệ thống** ở đáy. Bấm một mục thì cột bên cạnh liệt kê các trang con. Mở ứng dụng là vào **Tổng quan** (thả file hoặc dán link để bắt đầu, xem việc gần đây). Thanh trên có ô tìm (Ctrl K) và viên Neko cho biết việc đang chạy. Giao diện sáng/tối theo thiết lập của Windows.

**Hệ thống** có bốn trang: **Giao diện** (ngôn ngữ, chủ đề), **Dịch & xuất file** (chữ dịch, AI ngoài và tài khoản AI, bảng thuật ngữ, tải sẵn model, quy cách xuất file), **Module & chức năng** (bật/tắt từng chức năng hoặc cả cha) và **Máy & dữ liệu** (thư mục, thư viện Python, thành phần, giới hạn tài nguyên, cập nhật, cho người dùng từ xa, sao lưu).

**Những việc app không làm.** App không vượt cơ chế phát hiện bản quyền hay DRM, không vượt khoá chống tải. App không đọc kho cookie của trình duyệt: trang cần đăng nhập chỉ dùng file `cookies.txt` do bạn tự xuất. App không tự đổi tài khoản hay API key để lách hạn mức. Agent không tự đăng, xoá hay mua gì: mọi đề xuất của agent phải chờ bạn bấm (mỗi câu trả lời của agent vẫn tốn token AI, có giới hạn chi phí). Chỉ tải, cắt và đăng video bạn có quyền dùng.

> Các chức năng mới của 2.0 dưới đây (tải video, clip ngắn, ảnh bìa, theo dõi kênh, nội dung theo nền tảng, lịch nội dung, số liệu, giữ đăng nhập, sổ sản phẩm, video sản phẩm, trang link, sổ thu chi, tài khoản AI, bộ máy AI cho từng bước, thao tác của agent) **chưa được thử với nền tảng, tài khoản hay nhà cung cấp AI thật**. Hãy thử trên bài riêng tư hoặc dữ liệu thử trước.

## Dịch

### Video
Năm dòng xếp theo thứ tự làm việc (bấm tiêu đề dòng để mở/gập): nguồn → ngôn ngữ và nhận dạng → tính năng (kèm lồng tiếng) → video và hình ảnh đầu ra → file phụ đề và duyệt. Nút chạy nằm ở thanh dưới cùng. Thanh **preset** ở đầu lưu cả bộ thiết lập (kèm kiểu phụ đề) để chọn lại; thiết lập dùng lần cuối luôn được nhớ.

1. Chọn nguồn: tải file lên (chọn nhiều file để chạy hàng loạt), dán link, hoặc đường dẫn file trên máy.
2. Chọn ngôn ngữ và model nhận dạng (`tiny` nhanh nhất, `medium` chính xác nhất).
3. Chọn tính năng: phụ đề `.srt`, chèn chữ lên video, lồng tiếng, dịch chữ đang có trong hình.
4. Tuỳ chọn:
   - **Lồng tiếng**: giọng Windows, Piper, XTTS hoặc **VieNeu** (bản ONNX mặc định; bản Rust `vieneu-rust` là một file chạy riêng trong Hệ thống → Máy & dữ liệu → Thành phần, không cần Python); giữ nhạc nền; đọc theo vai (2–6 người, máy tự tách người nói); rút gọn câu dài (cần AI ngoài).
   - **Kiểu phụ đề trên video**: cỡ, màu, font (font thật của máy hoặc tự nhập), neo 9 điểm, viền và hộp nền chạy cùng lúc, bóng, giãn chữ, lề dọc theo % chiều cao khung, 6 hiệu ứng xuất hiện (hiện mờ, bật nảy, trượt vào, phát sáng, gõ từng chữ, tô sáng từng từ) và khung xem trước trực tiếp đổi theo 16:9 / 9:16.
   - **Xuất**: `.srt .vtt .ass .txt`, song ngữ, lọc ồn trước khi nhận dạng.
   - **Video chủ yếu là hát**: tick **"Video này chủ yếu là hát"** (hàng Ngôn ngữ, hoặc khối Dịch trong workflow, hoặc `--song` trên CLI) để bỏ bộ lọc giọng nói ngay lần đầu; không tick thì app tự nhận dạng lại khi lần đầu không ra lời.
   - **Đoạn cần dịch**: ô Từ/Đến (giây hoặc phút:giây). **Dịch thử 30 giây** chỉ xử lý 30 giây đầu của đoạn đó; file xuất có đuôi `.trich`.
   - **Vùng chữ**: khi bật dịch chữ trên video, kéo chuột trên khung để chỉ đọc chữ trong vùng (hoặc chọn 1/3 dưới cho phụ đề cứng). Chọn bộ đọc chữ trên video (`--ocr-engine easyocr|rapidocr|manga-ocr|ai`) hiện chỉ có ở dòng lệnh; trang web dùng `auto`.
   - **Khung dọc 9:16**: giữ đủ hình trên nền mờ, hoặc cắt lấy phần giữa; xuất 1080×1920.
5. Tick **Xem & sửa phụ đề** nếu muốn sửa lời và mốc thời gian trước khi xuất video (chỉ với một file). Ở bảng sửa có dạng sóng âm (bấm để nhảy tới), nút **Tách** (tại vị trí đang phát) và **Gộp ↓**. Dòng phụ đề có mốc vượt quá cuối video (quá 1 giây) làm bảng sửa không xuất được ("Danh sách dòng phụ đề không hợp lệ…"): sửa mốc của dòng đó rồi xuất lại.

**Khi job chạy**: hiện bước đang làm, phần trăm và thời gian còn lại (ở các bước đo được: nhận dạng, dịch, chữ trên video, lồng tiếng).

**Video không có tiếng**: app báo "Video không có tiếng" vì không có lời để làm phụ đề hay lồng tiếng. Muốn dịch chữ trên hình của video như vậy (ví dụ bản quay màn hình): chọn ngôn ngữ gốc, bật dịch chữ trên hình, tắt phụ đề, lồng tiếng và **Xem & sửa phụ đề**.

**Ước lượng thời gian** (dòng tóm tắt của phiếu, chỉ khi chọn một file tải lên và không đặt Từ/Đến): "Khoảng N phút trên máy này", tính từ các việc đã xong trước đó trên chính máy này với cùng model, cùng lồng tiếng/engine và cùng chế độ chữ trên hình. Chưa có ít nhất 2 việc như vậy thì app báo chưa ước lượng được.

**Làm tiếp** (dưới video đã xong, hoặc từ Công việc):
- **Đăng video này**: chuyển sang Lịch đăng với video đã chọn sẵn.
- **AI viết tiêu đề & mô tả**: từ phụ đề, kèm hashtag (cần nhà cung cấp AI; Ollama chạy trên máy được).
- **Ảnh bìa**: mở trang **Dịch → Ảnh bìa** với video này đã chọn sẵn.
- **Gợi ý đoạn làm short**: chấm theo nhịp nói, câu hỏi, câu cảm, con số (không xem hình); nút cắt đưa mốc thời gian sang tab Video.

**Bản nháp đang sửa** được giữ khi tải lại trang hoặc tắt app: mở **Công việc → Sửa tiếp**. Với job lồng tiếng, nút **▶ Nghe** đọc thử từng dòng và so độ dài với khung thời gian (dùng giọng chính, không theo vai).

**Logo**: dòng “Video và hình ảnh đầu ra” → chọn góc, tải ảnh PNG/JPG, chỉnh độ rõ.

Ngay trên nút chạy (Video, Dịch ảnh, Đọc kịch bản) có ô **Tên file kết quả**: gõ tên riêng hoặc dùng `{name} {lang} {date} {time}`; để trống thì theo **Quy cách xuất file** ở **Hệ thống → Dịch & xuất file**. Tên này dùng cho cả file tải về lẫn file xuất ra thư mục.

Bộ cài chỉ cài phần cơ bản. **Lần mở đầu tiên** app hỏi muốn tải thêm chức năng nào (tăng tốc NVIDIA, LaMa, XTTS, VieNeu-TTS, đọc chữ trên hình, đọc truyện, tách nhạc nền, tải video YouTube); bỏ qua cũng được. Trang nào cần phần chưa tải thì hiện nút tải ngay trên trang (cả cửa sổ Rust); tải xong trang mở ngay, không cần tải lại. Việc cần phần còn thiếu bị từ chối kèm tên phần đó. Nếu một bản cập nhật làm mất chức năng đã tải (bản cập nhật thay cả bộ thư viện Python), lần mở app sau đó khung chọn này tự mở lại, các phần bị mất đã đánh dấu sẵn, kèm câu báo riêng: model, giọng và dữ liệu vẫn giữ, chỉ cần bấm tải lại; trước khi tải lại, việc cần chúng bị từ chối. Hộp cập nhật không báo trước việc này.

Phần đã có (NVIDIA, LaMa, XTTS, VieNeu, OCR, truyện, tách nhạc, YouTube) có nút **Xoá**: gỡ thư viện đã tải và model của nó để lấy lại dung lượng, tải lại được bất cứ lúc nào.

**Chủ đề giao diện** (Hệ thống → Giao diện): Mặc định (sáng/tối theo Windows), Sáng, Tối, Cyberpunk, Phòng chiếu, Tương phản cao.

**Cho người dùng từ xa** (Hệ thống → Máy & dữ liệu): bật một trang riêng để người khác dùng dịch video và dịch ảnh trên máy bạn. Trang chạy ở cổng riêng (mặc định 8443), không có file, API key, agent hay cài đặt của bạn.

- Bấm **Tạo mã** cho từng người; mã chỉ hiện một lần. **Thu hồi** là mất quyền ngay, kèm xoá việc và file của người đó, kể cả việc vừa xong đúng lúc đó. Sai mã 10 lần thì địa chỉ đó bị khoá 15 phút.
- **HTTPS:** điền chứng chỉ `.pfx` thì trang phục vụ HTTPS ra mạng (tự mở cổng trên router và tường lửa). Để trống thì trang chỉ nghe trên `127.0.0.1`: đặt sau tunnel có HTTPS (`cloudflared tunnel --url http://127.0.0.1:8443`, Tailscale Funnel). **Chỉ đưa cổng của trang khách ra ngoài, không bao giờ đưa cổng chính của app (mặc định 5000)**, dù bằng cloudflared, ngrok hay mở cổng trên router. Chương trình tunnel chạy trên chính máy bạn, nên với app, khách từ internet trông như một kết nối từ máy này; tunnel nào tự xưng là `127.0.0.1` (đổi header `Host`) thì người lạ được coi là chính bạn: mở được Lịch đăng, tài khoản, cài đặt và mọi trang chỉ dành cho chủ máy. App không tự chặn được việc này.
- Giới hạn chỉnh được: dung lượng mỗi lần gửi, số việc mỗi người mỗi ngày, thời gian giữ kết quả; mỗi người một việc một lúc, tối đa 3 việc của khách cùng chờ. Kết quả của khách không chép vào thư mục xuất của bạn, không dùng AI ngoài.
- Trang chỉ chạy khi ứng dụng đang mở. File khách gửi được xử lý bằng ffmpeg và thư viện ảnh trên máy bạn: chỉ mời người bạn tin.

**Ghi nhớ cài đặt:** nhà cung cấp AI, API key (mã hoá, riêng cho từng nhà cung cấp), chức năng bật tắt, preset, workflow và skill được lưu trong thư mục dữ liệu (`data/prefs.json`), nên mở lại app không phải nhập lại và bản cửa sổ riêng dùng chung với bản web. Xoá ô API key là xoá key đã lưu. Mở app ở hai tab hay nhiều cửa sổ: ngay trước khi lưu, trang đọc lại bản mới nhất và chỉ ghi phần chính nó đã đổi, nên tab để quên không xoá thay đổi của tab kia (cài đặt chung, tài khoản AI, chức năng ẩn, workflow, skill, preset, bot, agent và giới hạn agent, bình luận mặc định). Lưu không tới được app thì trang tự thử lại sau 1, 4 và 15 giây; thay đổi chưa gửi được mà cửa sổ khác đã lưu bản mới hơn thì bản mới hơn được giữ và app báo cho bạn. App từ chối một lần lưu thì trang đặt lại giá trị đang lưu và báo lý do. Trang link đã được lưu ở cửa sổ khác thì app hỏi có thay bằng bản đang thấy không; chọn Huỷ để xem bản kia. Ở **Sổ sản phẩm**, **Sổ thu chi**, trình sửa **bot** và thẻ **Cho người dùng từ xa**, mục đã được lưu ở cửa sổ khác sau lúc bạn mở nó thì lần lưu của bạn bị từ chối ("Mục này vừa được sửa ở cửa sổ khác. Hãy tải lại rồi sửa lại."): chưa có gì bị ghi đè, hãy mở lại rồi sửa lại. Bản web và cửa sổ Rust đều làm như vậy. Ở trang Agent cũng vậy trong trường hợp hiếm agent vừa được lưu ở nơi khác đúng lúc bạn lưu; app hiện bản đang có. Mục đã xoá ở cửa sổ khác (sản phẩm, agent, bot, khoản thu chi) không bị tạo lại khi bạn bấm Lưu.

**File cài đặt bị hỏng** (máy tắt đột ngột, đồng bộ lỗi): app giữ file cũ thành file `.bad`, lấy lại phần còn đọc được và báo một lần số cài đặt và key đã lấy lại (hoặc không lấy lại được gì). Mở các trang cài đặt xem lại và nhập lại key còn thiếu. Nếu lúc bấm Lưu app mới phát hiện file hỏng thì lần lưu đó chưa được ghi: bấm Lưu thêm một lần. File cài đặt bị chương trình khác giữ thì app báo lỗi và không ghi gì; sao lưu lúc đó cũng báo lỗi thay vì tạo một bản thiếu cài đặt.

**Ô API key đã lưu** chỉ hiện `********`, app chỉ giữ key mã hoá trên máy này và không đưa key về trang. Muốn thay key: bấm vào ô, chọn hết (Ctrl+A) rồi gõ key mới. Muốn xoá key: chọn hết rồi xoá trống và lưu. Để nguyên dấu `********` thì key cũ được giữ.

**Sao lưu và chuyển máy** (Hệ thống → Máy & dữ liệu): xuất một file gồm các mục bạn tick (cài đặt giao diện, chức năng bật tắt, preset; workflow; skill; agent và skill của agent; ghi nhớ và lịch sử; giới hạn; mẫu link affiliate; sổ sản phẩm, số liệu bài đăng, sổ thu chi, trang link, theo dõi kênh (năm mục này mới ở 2.0; khi nhập sổ sản phẩm, sổ thu chi, trang link thì chỉ thêm cái máy chưa có, không ghi đè; kênh theo dõi gộp theo link và nhập vào ở trạng thái tắt); bot và danh sách ID; API key, token bot, tài khoản mạng xã hội) và, nếu muốn, từng giọng đọc, giọng đã train (kèm bản ghi âm), model. Chỉ dữ liệu thì là `.json`, kèm giọng/model thì là `.zip` có `manifest.json` theo hợp đồng [backup-manifest.schema.json](backup-manifest.schema.json): file sai định dạng, thiếu, thừa hoặc bị sửa đều bị từ chối. Trên máy khác, chọn file, bấm **Đọc file**, tick mục muốn lấy rồi **Nhập**; giọng và model đã có thì giữ nguyên. **Model có thể chứa mã chạy được: chỉ nhập file bạn tin.** Từ 2.0, khi đọc file, mục nào có model dạng `.pt`, `.pth`, `.th`, `.bin` thì ghi số file như vậy; bấm **Nhập** mà có file loại này cần chép thì app hỏi lại, không đồng ý thì không nhập gì. Key và token chỉ được xuất khi có mật khẩu (từ 8 ký tự, mã hoá AES). Mã bí mật của trigger webhook và header của khối **Gọi HTTP** trong Workflow cũng chỉ nằm trong phần có mật khẩu; xuất không mật khẩu thì hai ô này để trống. Nhập file đó lại trên chính máy cũ thì app giữ giá trị máy đang có; trên máy khác thì webhook cần địa chỉ mới và header phải gõ lại. Bản sao lưu không mật khẩu làm bằng bản trước 2.0 có chứa hai thứ này: hãy xoá file đó, hoặc coi các token đó đã lộ và đổi token mới. Agent nhập vào nhận quyền mặc định, trừ khi bạn tick “Khôi phục cả quyền và giới hạn của agent”. ID Admin của bot **không bao giờ** lấy từ file (kể cả khi tick ô đó): máy giữ ID Admin đang có, vai trò admin trong file thành người dùng thường, và nếu file có ghi ID Admin thì app nhắc bạn tự đặt lại ở tab Agent. Bot nhập xong ở trạng thái tắt. Không gồm video đã xuất.

**Chat:** nút **Chat với agent** ở góc dưới phải, mở được từ mọi tab (Enter để gửi).

**Telegram / Discord** (tab Agent, có hướng dẫn lấy token ngay trong app): nhắn cho agent từ điện thoại. **Phân quyền:** ID bạn nhập vào ô **Admin** (mỗi nền tảng một ID, chỉ đặt được trong app) có toàn bộ quyền của agent. ID khác phải thêm vào danh sách mới được trả lời, và mặc định chỉ trò chuyện; bạn tick thêm quyền cho từng ID (đọc ghi nhớ, dùng model mạnh, đọc từng mục), không bao giờ vượt quyền của agent. Chỉ Admin ghi được vào bộ nhớ, lịch sử chat tách theo người. Trong nhóm hoặc kênh chung, mọi người đều đọc được câu trả lời cho Admin, nên chat riêng với bot khi hỏi chuyện riêng; token và API key của bot lưu mã hoá; giới hạn chi phí vẫn áp dụng; chỉ chạy khi app đang mở.

**Mỗi tài khoản bot (token) chỉ nên lưu ở một bot.** Hai bot Telegram lưu cùng một token thì chỉ bot đứng trước trong danh sách chạy; bot kia hiện dòng trạng thái "không chạy: bot “…” đang dùng cùng token, một tài khoản bot chỉ chạy ở một bot" (tắt bot đứng trước thì bot kia chạy). Hai bot Discord cùng token chia nhau theo kênh: bot đứng sau chỉ đọc những kênh mà bot đứng trước không đọc, và không chạy nếu không còn kênh nào của riêng nó. Một tin mà Telegram hay Discord đưa cho app hai lần chỉ chạy lệnh một lần.

Lệnh của Admin: `!jobs`, `!stop <id>`, `!run <tên workflow>`, `!retry <id>`. `!retry` chạy lại một lần chạy workflow bị lỗi (trừ khi khối Đăng bài của lần chạy đó đã xếp lịch bài: chạy lại sẽ đăng trùng, nên bot từ chối; xem trang **Lịch đăng**, hoặc gửi `!run <tên workflow>` nếu vẫn muốn chạy lại cả workflow), hoặc đăng ngay một bài bị lỗi hay bị lỡ giờ. Bài **không rõ đã đăng được chưa** thì `!retry <id>` chỉ trả lời lời nhắc kiểm tra trên trang của nền tảng, kèm số lần bài đã được thử; kiểm tra xong mà bài chưa có thì gửi đúng lệnh bot đưa ra, `!retry <id> sure <số lần>` (ví dụ `!retry 12 sure 1`). Thiếu số lần thì bot nhắc gõ đủ lệnh. Bot báo "Bài này đã được gửi lại sau lúc bạn xem" nghĩa là số lần bạn gõ đã cũ: kiểm tra lại trên trang rồi gửi `!retry <id>` để nhận số mới. Một lần chạy workflow bị ngắt giữa khối Đăng bài thì `!retry` và `!run` cho workflow đó hỏi trước: xem Lịch đăng, chưa có bài nào của lượt đó thì gửi `!retry <lượt> sure`. ID mà Telegram dùng chung cho mọi tin gửi ẩn danh thay mặt nhóm hay kênh không thêm được vào danh sách: nhờ người đó nhắn riêng cho bot bằng tài khoản của họ.

**Nhà cung cấp AI** (Hệ thống → Dịch & xuất file, thẻ **Cải thiện câu chữ bằng AI ngoài**): Ollama (tại máy), Anthropic, OpenAI, Gemini, Qwen, DeepSeek, Kimi, GLM, Mistral, Groq, Grok, OpenRouter. Để trống Model thì dùng model mặc định; API key được lưu mã hoá trên máy này (xem **Ghi nhớ cài đặt** ở trên). Key Qwen gắn theo vùng: nếu không phải vùng quốc tế (Singapore) thì nhập Base URL của workspace.

**Tài khoản AI** (2.0, Hệ thống → Dịch & xuất file): lưu nhiều tài khoản, mỗi tài khoản gồm Tên, Nhà cung cấp, model, URL và API key (lưu mã hoá trên máy, chỉ hiện `********`). Bấm **Thêm tài khoản** để thêm. Chọn tài khoản ở ô **Tài khoản AI đang dùng** (hoặc **Không dùng**) hoặc bấm **Dùng** trên thẻ của nó; có từ 2 tài khoản thì thanh trên có ô đổi nhanh. Đổi tài khoản không phải nhập lại key: mỗi tài khoản giữ key riêng. Nút **Thử** gửi một yêu cầu nhỏ và báo: được, sai key, hết hạn mức, không kết nối được. Các chỗ dùng AI (việc dịch, thu thập dữ liệu, agent, workflow) dùng chung tài khoản đang chọn; riêng **Thư mục theo dõi** dùng nhà cung cấp lưu trong preset của nó, với key đã lưu cho nhà cung cấp và địa chỉ đó. **App không tự đổi tài khoản khi hết hạn mức hay key bị từ chối**: chỉ đổi khi bạn bấm. Lần đầu mở bản 2.0, thiết lập nhà cung cấp cũ được chuyển thành một tài khoản.

**Bộ máy AI cho từng bước (2.0)**: mặc định mọi bước chạy trên máy. Bạn có thể cho từng bước dùng tài khoản AI đang chọn thay cho máy:
- Trang **Video** (và node **Dịch** của Workflow): ô **Nhận dạng giọng nói bằng** → **AI qua API** (gửi âm thanh của video; cần chọn ngôn ngữ nguồn; tối đa khoảng 100 phút âm thanh), ô **Bộ máy dịch** → **AI** (gửi lời phụ đề). Khi dịch bằng AI, bước cải thiện câu chữ được bỏ qua.
- Lồng tiếng (trang Video và node lồng tiếng của Workflow): ô **Engine** → **AI qua API**, gõ tên giọng ở ô bên cạnh (ví dụ `alloy` với OpenAI, `troy` với Groq). Gửi câu lồng tiếng (chữ).
- Trang **Dịch ảnh**: ô **Đọc chữ (OCR)** → **AI đọc ảnh** (với kiểu Truyện tranh; gửi ảnh cắt quanh từng vùng chữ), ô **Bộ máy dịch** → **AI** (gửi chữ đọc được).
- Dưới mỗi lựa chọn, app ghi rõ thứ gì được gửi ra khỏi máy và gửi tới đâu. Chưa chọn nhà cung cấp AI thì việc bị từ chối.
- Âm thanh (nhận dạng giọng nói và giọng đọc) chỉ dùng được với **OpenAI**, **Groq** hoặc máy chủ tương thích OpenAI trên máy này; nhà cung cấp khác bị từ chối. Model giọng đọc mặc định của Groq chỉ đọc tiếng Anh; với Groq, câu dài hơn 200 ký tự được tách thành nhiều đoạn để đọc.
- Bước đã chọn AI mà AI lỗi thì việc báo lỗi, **không tự quay về chạy trên máy**. AI trả thiếu dòng hoặc trùng số dòng thì app hỏi lại theo nhóm nhỏ hơn; vẫn không được thì việc báo lỗi kèm số dòng, không tự bịa hay bỏ dòng. AI trả một dòng trống thì chỉ dòng đó được hỏi lại riêng một lần; vẫn trống (như dòng "♪" hay tiếng cười) thì dòng đó giữ nguyên chữ gốc, không dịch.

**Tự động & AI → Agent**: trợ lý có cơ sở dữ liệu riêng (`data/agent.db`, SQLite): hỏi đáp, ghi nhớ, skill riêng. Dùng tài khoản AI đang chọn ở Hệ thống → Dịch & xuất file (Ollama trên máy thì không gửi gì ra ngoài). Tạo được nhiều agent (mặc định tối đa 5); mỗi agent có quyền riêng (ghi nhớ, tìm ghi nhớ, và được đọc mục nào: lịch sử việc, thư viện giọng, lịch đăng, link affiliate, thư mục theo dõi; chỉ đọc, không bao giờ đọc tài khoản hay token, và chỉ đổi được trong app), chọn model **thủ công** hoặc **tự động** (bắt đầu bằng model rẻ, tự chuyển sang model mạnh khi câu hỏi khó; cùng một nhà cung cấp), số bước, token mỗi câu trả lời, số lần gọi AI mỗi ngày. **Kiểm soát chi phí:** giới hạn token mỗi ngày cho tất cả agent và ngân sách theo giá bạn nhập; chạm giới hạn thì ngừng gọi AI đến hết ngày. Chi phí hiển thị là ước tính. **Xuất** ra file JSON (skill, ghi nhớ, lịch sử; không có API key) và **Nhập** vào máy khác; gói `skills.json` của tab Skill AI cũng nhập được.

**Agent đề xuất thao tác (2.0)**: ở trang Agent, tick **Được đề xuất thao tác** và các nhóm thao tác cho phép. Khi chat trong app, agent có thể đề xuất một việc: mở một trang; mở trang Video, Cắt clip ngắn hoặc Ảnh bìa đã điền sẵn (bạn tự bấm nút của trang), hoặc mở trang Video sản phẩm (bạn tự chọn ảnh và bấm tạo); mở bài đăng đã điền sẵn ở Lịch đăng (bạn vẫn tự bấm **Lên lịch**); dịch một link hoặc một file trong thư mục nhập/xuất, tải một video về máy (một link, không dịch), đọc văn bản thành tiếng (tối đa 5000 ký tự), đọc một trang web, chạy một workflow đã lưu. Mỗi đề xuất hiện thành thẻ trong khung chat: bấm **Làm** thì mới chạy, bấm **Bỏ** thì thôi; thẻ hết hạn sau 10 phút và chỉ dùng được một lần. Không có thao tác nào đăng bài, xoá, đổi cài đặt hay key; agent không chạy được workflow đang tắt, workflow có khối đăng bài, gửi tin, gọi HTTP, đọc trang web, ghi file, Hỏi AI hoặc Agent AI, hay workflow gửi video hoặc phụ đề tới nhà cung cấp hoặc địa chỉ AI khác cái đã lưu ở Hệ thống → Dịch & xuất file: các workflow đó bạn tự chạy ở trang Workflow. Dịch link có thể dùng tài khoản AI đang chọn nếu thiết lập dịch dùng AI ngoài. Tối đa 1 đề xuất mỗi câu trả lời, 5 đề xuất mỗi 10 phút; link về máy này hoặc mạng nội bộ bị từ chối. Bot Telegram/Discord không có thao tác, chỉ chat trong app.

**Hệ thống → Máy & dữ liệu → Giới hạn tài nguyên**: số luồng CPU, số việc chạy cùng lúc, ưu tiên thấp, tắt card đồ hoạ.

Chọn một chức năng máy chưa có (XTTS, LaMa, OCR, tách nhạc) thì app bắt buộc tải xong mới dùng được.

**Card AMD:** xuất video được tăng tốc bằng AMF; nhận dạng giọng nói chạy bằng CPU (ROCm cho Windows chưa có bản đi được với Python của app).

**Hệ thống → Máy & dữ liệu → Thư viện Python** kiểm tra gói nào thiếu, cũ hơn bản đã thử hoặc không tương thích rồi tải đúng phiên bản. Chọn lấy thư viện từ **App** (tải về thư mục app) hoặc **Máy này** (dùng gói có sẵn trên máy, chỉ tải phần thiếu vào thư mục dữ liệu; Python của máy không bị sửa; cần Python 3.10+; khi chuyển sang, việc hiện "Tạo môi trường Python…" trong lúc app dựng môi trường riêng). Đang dùng của máy thì không xoá được thành phần.

**Hệ thống → Máy & dữ liệu → Thành phần** liệt kê các phần tuỳ chọn (gói GPU, LaMa, XTTS, VieNeu-TTS, OCR, truyện, tách nhạc, YouTube, thư viện PyTorch dùng chung) và tải về khi có mạng. Cuối thẻ có nút **Tắt ứng dụng**: bản web không có cửa sổ lệnh nên tắt ở đây (bản desktop chỉ cần đóng cửa sổ).

- **Tải, cập nhật, gỡ (2.0)**: tải một phần thì tải luôn phần nó cần (ví dụ thư viện PyTorch dùng chung). Mỗi lúc chỉ cài hoặc gỡ một phần: ở thẻ này các nút bị khoá trong lúc một phần đang cài; nếu một phần khác được bấm tải từ chỗ khác (nút tải trên một trang, hộp chọn lần đầu) trong lúc đó thì nó hiện **Đang chờ** và cài sau (nếu phần đầu đã mang nó về thì không cài lại). Bản mới được cài đè rồi kiểm bằng lệnh thật; chỉ khi chạy được app mới dọn gói và model cũ không còn dùng, và báo "Đã giải phóng N MB". File app không tự xoá (nằm ngoài thư mục app và thư mục dữ liệu, ví dụ model trong thư mục dùng chung của bản 1.x) hoặc xoá không được hiện ở khung **Cần bạn xoá tay** với đường dẫn đầy đủ, nút mở thư mục và **Thử xoá lại**. Model nằm trong thư mục `models/` của app.
- **Gói ngoại tuyến**: trên máy có mạng, bấm **Xuất gói “…”** để đóng một phần (kèm phần nó cần, và model nếu máy đã có) thành file `.zip` ở thư mục xuất. Trên máy không mạng, nhập đường dẫn file ở **Nhập gói ngoại tuyến (.zip)** rồi **Cài từ gói**. Gói phải làm cho đúng phiên bản app này; mọi file được kiểm mã băm trước khi cài, lỗi thì không cài gì. Không phải phần nào cũng đóng gói được (ví dụ gói GPU, XTTS, YouTube). **Chỉ nhập gói do người bạn tin tạo.** Gói không do chính bản cài này tạo thì app hỏi lại trước khi cài, vì thư viện trong gói sẽ chạy trên máy; không đồng ý thì không cài gì. Cửa sổ Rust chưa cài được gói ngoại tuyến: dùng bản web.
- **Chuyển dữ liệu 1.x**: lần đầu mở bản 2.0, app tự lưu một bản sao `data/backup-1.x-<ngày>.zip` (không có key, token) rồi mới nâng dữ liệu; sao lưu lỗi thì không đổi gì và thử lại lần mở sau. Đã có bản sao 1.x này thì các lần mở sau giữ nguyên nó, không thay bằng dữ liệu đã đổi từ đó. File mang tên đó mà không đọc được như một bản sao lưu (bị cắt ngắn, rỗng) thì không được tính: app tạo bản sao mới. Bản sao 1.x đang bị chương trình khác giữ thì app chờ lần mở sau, không coi là hỏng.

**Hệ thống → Máy & dữ liệu → Cập nhật**: xem phiên bản và ngày phát hành mới nhất, chỉ tải module đã đổi (ứng dụng, giao diện, thư viện…), kiểm tra SHA-256, rồi đóng app, thay file và mở lại. Nút **Kiểm tra bản mới** mở bảng cập nhật: từng module đã cài hay chưa, đã là bản mới chưa, dung lượng cần tải. Tự kiểm tra mặc định **tắt**; bật lên thì app kiểm tra mỗi n ngày (nhập được số lẻ, vd 0.5) và tự hiện bảng khi có bản mới. Trong bảng có thể chọn không nhắc lại trong một khoảng thời gian hoặc tắt tự kiểm tra. Không có gì được cài nếu bạn chưa bấm. Repo riêng tư nên cần nhập token GitHub chỉ đọc một lần (lưu dạng mã hoá). Chỉ áp dụng cho bản cài bằng bộ cài từ bản này trở đi.

### Tải video
**Dịch → Tải video**: tải video về máy mà không dịch (Bilibili, Douyin, TikTok, trang sản phẩm affiliate… và mọi trang yt-dlp đọc được, cùng link file video trực tiếp).

1. Dán link hoặc nguyên đoạn chia sẻ mà app khác đã copy (nhiều link cũng được; mã `BV…` của Bilibili tự thành link). Link affiliate bọc ngoài được gỡ ra link gốc.
2. Bấm **Kiểm tra**: app xem từng link mà chưa tải. Link trang không có video thì app tìm video trong trang ("tìm thấy trong trang"); danh sách phát chỉ tải video đầu tiên.
3. Tick video cần lấy rồi bấm **Tải N video đã chọn**.
4. Ở thẻ **Video đã tải**: **Tải về** máy đang dùng, **Dịch video này**, **Đăng bài**, **Xoá** hoặc **Huỷ**.

Giới hạn: tối đa 20 link mỗi lần, 2 video tải cùng lúc; file trên 4000 MB bị từ chối (yt-dlp chỉ chặn được khi máy chủ báo trước dung lượng, video chia mảnh HLS/DASH thì không). Link trỏ về máy này hoặc mạng nội bộ bị từ chối, kể cả khi bị chuyển hướng giữa chừng. Link file trực tiếp được kiểm theo nội dung chứ không theo tên: video và âm thanh thật được giữ (app ghi lại một bản sạch gồm hình và mọi rãnh tiếng; `.ts` lưu thành `.mkv`, `.aac` thành `.m4a`), còn lại bị từ chối với câu "Loại file không được hỗ trợ". Video tải qua yt-dlp cũng được kiểm và ghi lại thành bản sạch như vậy. Ổ đĩa đầy thì app báo "Không đủ chỗ trống trên ổ đĩa": xoá bớt file hay việc cũ (hoặc chuyển thư mục dữ liệu sang ổ khác) rồi tải lại. Link YouTube cần phần tải thêm **YouTube** (hoặc `deno`/`node` có sẵn). Trang cần đăng nhập: mở **File cookies.txt cho trang cần đăng nhập**, dán đường dẫn đầy đủ tới file `cookies.txt` bạn tự xuất rồi **Lưu**. App chỉ lưu đường dẫn, không đọc trình duyệt; mỗi lần tải dùng một bản chép riêng của file, nên file của bạn không bị ghi lại. App không vượt khoá chống tải hay DRM. **Chỉ tải video bạn có quyền dùng.** Chỉ dùng được trên chính máy chạy app.

### Cắt clip ngắn
**Dịch → Cắt clip ngắn**: cắt một video đã dịch (job xong, có phụ đề) thành nhiều clip, mỗi clip bắt đầu và kết thúc trọn câu. Mở từ menu hoặc nút **Cắt thành clip ngắn** dưới video đã xong.

1. Chọn **Video đã dịch**, **Độ dài mỗi clip** (15–30, 30–60 hoặc 60–90 giây), tuỳ chọn **Từ khoá ưu tiên**.
2. Bấm **Đề xuất clip**: app chấm điểm theo luật cố định (không dùng AI), trả tối đa 8 clip không chồng nhau. Có nhà cung cấp AI ở Hệ thống → Dịch & xuất file thì thêm nút **Nhờ AI xếp hạng** (chỉ gửi chữ phụ đề, chỉ đổi thứ tự).
3. Sửa **Bắt đầu/Kết thúc**, lùi/tiến một câu, **Phát** để nghe; **Thêm clip tại chỗ đang phát**.
4. Chọn **Khung hình** (giữ nguyên, 9:16 cắt giữa, 9:16 nền mờ), **Cắt từ** video đã dịch hoặc video gốc, **Chèn phụ đề chữ to**, rồi **Cắt N clip**.

Mỗi lần cắt 1–20 clip, mỗi clip tối đa 180 giây, không chồng nhau. Cắt bằng ffmpeg trên máy; kết quả là một việc mới (`.clip-01.mp4` kèm `.srt`) trong Công việc.

### Ảnh bìa
**Dịch → Ảnh bìa**: chọn một khung hình của video, thêm chữ, xuất ảnh. Vẽ hoàn toàn trong trình duyệt, không dùng AI.

1. Chọn **Video của job đã xong** hoặc **Hoặc chọn video trên máy**, kéo thanh để chọn khung hình hoặc bấm **Gợi ý khung hình**.
2. **Chữ trên ảnh**: chọn mẫu (Chữ lớn dưới, Chữ trên + dưới, Một dòng giữa), tối đa 3 khối chữ, mỗi khối 200 ký tự; chỉnh cỡ, màu, viền, căn, vị trí, dải màu phía sau. Kéo chữ trên ảnh xem trước hoặc dùng phím mũi tên.
3. **Xuất ảnh**: 1280×720 (YouTube), 1080×1920 (dọc) hoặc 1080×1080 (vuông); PNG/JPEG; tuỳ chọn chèn logo đã lưu ở trang Video (mục Logo). **Lưu ảnh bìa** ghi vào kết quả của job (`thumbnail.png`); **Tải ảnh bìa xuống** chỉ tải về. Video chọn từ máy thì chỉ tải xuống được.

Ảnh lưu tối đa 8 MB và khoảng 16,7 triệu điểm ảnh (bằng 4096×4096). Nút **Ảnh bìa** dưới video đã xong mở trang này với video đó đã chọn sẵn.

### Thư mục theo dõi
Chọn thư mục và một preset rồi bật. Video thả vào **từ lúc bật** được dịch ngay khi chép xong. App phải đang mở; nếu preset dùng AI ngoài thì app lấy key đã lưu cho nhà cung cấp và địa chỉ đó (không ghi key vào file thư mục theo dõi), chưa lưu key thì AI ngoài không chạy. Mỗi video chỉ được dịch một lần: app ghi dấu "đã thấy" xuống đĩa rồi mới bắt đầu (chưa ghi được thì chờ lượt quét sau), và file vắng mặt một lượt rồi quay lại không bị dịch lại. File đã xoá được quên sau một ngày.

Từ 2.0, app nhớ cả **nội dung** của từng file đã bắt đầu dịch (với thiết lập đang dùng, tối đa 5000 file): file bị chương trình đồng bộ chạm vào mà nội dung không đổi, hay cùng nội dung dưới tên khác (tải lần hai, `clip (1).mp4`), không được dịch lần nữa, nên không tốn thời gian hay tiền AI hai lần. Đổi thiết lập của thư mục theo dõi thì app nhớ lại từ đầu. Hệ quả cần biết: file có việc dịch bị lỗi mà bạn thả lại vào thư mục (vẫn nội dung đó) **không được dịch lại và app không báo gì**; hãy dịch file đó ở trang Video. File trong thư mục không thật sự là video (ví dụ danh sách phát đặt tên `.mp4`) kết thúc với "Loại file không được hỗ trợ" ở dòng việc của nó. File `watch.json` bị mất danh sách file đã biết (sửa tay, đồng bộ lỗi) thì các file đang có trong thư mục được ghi nhận là đã biết, không file nào bị dịch lại.

### Dịch màn hình
Chỉ có ở **bản cửa sổ riêng** (bản web không hiện mục này). Tab **Dịch màn hình**: bấm **Bắt đầu dịch màn hình**, kéo chuột trên hình để tạo các vùng (tối đa 8), mỗi vùng có ngôn ngữ và **độ trễ** riêng. Bản dịch phủ thẳng lên màn hình chính, chuột và bàn phím đi xuyên qua; chỉnh được cỡ chữ, độ đậm nền; **Ctrl+Shift+T** để ẩn/hiện. Đọc chữ (bộ đọc tự động theo ngôn ngữ, xem **Đọc chữ trên hình theo ngôn ngữ** ở dưới) và dịch (Argos) chạy trên máy; lần đầu mỗi cặp ngôn ngữ cần nạp hoặc tải model. Tick **Dùng AI ngoài để câu dịch hay hơn** để gửi riêng phần chữ cho nhà cung cấp đã chọn ở Hệ thống → Dịch & xuất file. Máy không có card đồ hoạ thì mỗi lần đọc mất vài giây.

### Quay & chụp màn hình
Chỉ dùng được trên **chính máy chạy ứng dụng** (máy khác trong mạng bị từ chối). Mở **Dịch → Quay & chụp màn hình**:

1. **Chọn nguồn:** chọn toàn màn hình (hỗ trợ đa màn hình và tỉ lệ DPI riêng từng màn), một cửa sổ đang mở (kể cả khi bị cửa sổ khác che một phần), hoặc khoanh **Vùng chữ nhật** cần quay/chụp. Bấm **Làm mới** để cập nhật danh sách cửa sổ và ảnh xem trước.
2. **Chụp ảnh nhanh:** chọn định dạng `.png`, `.jpg` hoặc `.webp`, tuỳ chọn hiện con trỏ chuột, rồi bấm **Chụp màn hình**. Ảnh được lưu vào thư mục xuất của app.
3. **Quay video màn hình:** chọn tốc độ khung hình (**30** hoặc **60 FPS**), tuỳ chọn thu **Âm thanh hệ thống**, **Âm thanh riêng cửa sổ** (Windows 10/11) hoặc **Micro**, bật/tắt con trỏ chuột, viền cửa sổ và ghi nhật ký con trỏ (`.cursor.json`). Hỗ trợ **Tạm dừng / Tiếp tục** ngay khi đang quay và tự dừng an toàn khi ổ đĩa sắp đầy.
4. **Chuyển nhanh sau khi quay:** bấm để đưa thẳng file vừa quay sang **Dịch video**, **Cắt clip ngắn** hoặc **Đăng bài**.

### Dịch giọng nói
Tab **Dịch giọng nói**: chọn **Micro** hoặc **Âm thanh máy tính** (bản cửa sổ riêng nghe toàn bộ tiếng máy đang phát; bản web thì chia sẻ một tab và tick “Chia sẻ âm thanh”), chọn ngôn ngữ rồi bấm **Bắt đầu nghe**. Mỗi câu được nhận (Whisper) và dịch (Argos) trên máy khi người nói ngừng một chút. Tuỳ chọn: đọc to bản dịch bằng giọng offline của Windows (trong lúc đọc thì không nghe), phụ đề đè lên màn hình (bản cửa sổ riêng), AI ngoài chỉ nhận chữ. Máy chậm không theo kịp thì bỏ bớt câu cũ; chọn model `tiny` để nhanh hơn.

### Dịch ảnh
Chọn **Kiểu ảnh**: **Truyện tranh / manga** (gom theo bong bóng thoại, manga-ocr cho tiếng Nhật), **Ảnh thường** (biển hiệu, poster, bao bì: giữ màu chữ gốc) hoặc **Tài liệu / ảnh chụp màn hình** (dịch theo đoạn, canh trái).

Chọn ảnh, `.zip`/`.cbz` hoặc thư mục trên máy, chọn ngôn ngữ, bấm **Dịch ảnh**. File `.zip`/`.cbz` có quá 5000 trang hoặc giải nén ra quá 4 GB bị từ chối. Sau khi xong, tải JSON, sửa `text`/`bbox`/`erase`, chọn lại file và bấm **Áp dụng JSON đã sửa** để xuất lại mà không cần OCR lại.

**Đọc chữ trên hình theo ngôn ngữ (2.0)**: ở chế độ tự động, app đọc phần lớn ngôn ngữ (chữ Latin, Trung, Nhật, Hàn, Nga, Ukraina, Hy Lạp, Ba Tư) bằng RapidOCR; chỉ tiếng Việt, Hindi, Thái và Ả Rập dùng EasyOCR (phần tải thêm **Đọc chữ trong ảnh**, cần thư viện PyTorch). Mẫu đọc chữ Hàn, Nga/Ukraina, Hy Lạp và Ba Tư được tải một lần khi dùng lần đầu (có kiểm SHA-256). Tiếng Do Thái chưa đọc được: app báo rõ thay vì chạy rồi lỗi. Dịch chữ trên video và dịch màn hình luôn dùng chế độ tự động này. Trang Dịch ảnh: chế độ **Tự chọn** cũng theo quy tắc này (riêng truyện tiếng Nhật đọc chữ bằng manga-ocr nếu đã tải); ô chọn bộ đọc (chỉ ở kiểu Truyện tranh) có manga-ocr, EasyOCR và AI, không có RapidOCR; chọn riêng RapidOCR chỉ làm được ở dòng lệnh (`--ocr-engine rapidocr`). Cách chọn bộ đọc này chưa được chạy thử trên video, ảnh, truyện hay màn hình thật.

### Đọc kịch bản
Mỗi dòng một lượt: `Tên vai: lời thoại` hoặc `[Tên vai] lời`. Chọn giọng cho từng vai. Cảm xúc: `An (giận): Thôi đi!`. Kết quả là một file `.wav` và `.srt`.

### Soạn video
Dựng MP4 từ mẫu HTML dựng sẵn hoặc HTML dán vào ngay trên máy qua Edge headless (không dịch vụ ngoài, không cần phần mềm dựng phim) — cũng có khối **Soạn video** trong workflow. Chọn cỡ khung (1280×720, 1920×1080, 1080×1920), fps (24/30/60), độ dài 0,1–60 giây, dữ liệu `{{tên}}`, nhạc nền tuỳ chọn; bấm xem trước một khung PNG. HTML phải có `window.__seek(seconds)`; hai lần dựng cùng đầu ra cho file giống từng byte; `{{value}}` chỉ là chữ.

### Phân tích video
Chọn video tham khảo, app cắt cảnh thật bằng bộ lọc `scene` của ffmpeg (mốc thời gian và độ tin là số thật) và lập bảng số thứ tự, khoảng giờ, độ tin, khung hình đại diện — cũng có khối **Phân tích** trong workflow. Tick **Nhận dạng bằng AI** để thêm cho từng cảnh loại (quay thật / AI sinh / màn hình-code), mô tả ngắn và hướng làm lại theo các khối sẵn có; cần cấu hình AI ở Hệ thống → Dịch & xuất file, lỗi giữa chừng thì bảng local vẫn còn.

### Workflow
Node **Dịch** có ô Từ/Đến, node **Dịch chữ** chọn vùng, node **Khung hình & logo** xuất dọc 9:16 và chèn logo. Kéo khối vào khung, nối chấm bên phải với chấm bên trái, rồi **Chạy workflow**. Có thể xuất/nhập JSON. Node **Agent AI** cho phép chọn skill và viết lệnh riêng; nối nhiều agent thì đầu ra bước trước là đầu vào bước sau (tối đa 5 bước, mỗi lệnh kèm skill 8000 ký tự, tổng 24000).

**Nhiều workflow:** chọn, đặt tên, nhân bản hoặc xoá ở thanh trên cùng. Có tìm node, phóng to/thu nhỏ (nút hoặc Ctrl + lăn chuột), kéo nền để di chuyển, nhân bản node, hoàn tác và làm lại (Ctrl+Z, Ctrl+Y).

**Hoàn tác và bàn phím:** Ctrl+Z lùi một bước, Ctrl+Y hoặc Ctrl+Shift+Z làm lại (cũng có hai nút ↶ ↷ ở thanh trên; nhớ tối đa 100 bước cho mỗi workflow, mất khi đóng trang). Khi con trỏ đang ở trong một ô nhập thì phím này lùi chữ trong ô, không lùi workflow. Bàn phím trên một khối: Tab sang khối kế (từ trái sang phải), mũi tên di chuyển 10 px (giữ Shift: 50 px), Delete xoá khối, Enter vào ô nhập đầu tiên của khối (Esc để quay lại khối), C bắt đầu nối dây từ khối này (Shift+C: từ cổng "sai" của Điều kiện) rồi Enter trên khối đích để nối; Enter lần nữa trên khối đã nối thì gỡ dây. Mỗi khối cũng có danh sách **Nối tới…** để nối hoặc gỡ không cần chuột.

**Mở Workflow ở hai tab:** từ 2.0, một tab chỉ lưu workflow mà chính nó đã sửa, và tự tải lại khi tab kia lưu, nên tab để quên không ghi đè bản sửa mới hơn (lịch sử hoàn tác của tab được tải lại bị xoá); workflow đã xoá ở tab kia không bị tạo lại. Cài đặt cũng vậy (xem **Ghi nhớ cài đặt**). Cửa sổ desktop mở cạnh một tab web chưa được thử.

**Chạy lại sau một lượt bị ngắt:** lượt chạy trước kết thúc lỗi (bấm Dừng, app tắt hay bị buộc đóng, hoặc một khối lỗi) sau khi khối Đăng bài đã chạy thì bấm chạy sẽ được hỏi trước, vì có thể một số bài đã vào lịch đăng. Chọn Huỷ, mở Lịch đăng xem các bài của workflow này; chưa có bài nào thì chạy lại và chọn OK. Nếu app không ghi được lịch sử chạy, khối Đăng bài không xếp bài nào và báo "Không ghi được lịch sử chạy nên chưa xếp lịch đăng bài nào. Thử chạy lại.": chạy lại, vẫn lỗi thì kiểm tra ổ đĩa còn chỗ và thư mục dữ liệu có ghi được không. Lượt chạy do trigger bị cắt vì app tắt hay bị buộc đóng hiện trong **Lịch sử chạy** (một lần) với lý do "App tắt giữa lúc chạy.".

**Lịch sử chạy không đọc được:** file lịch sử chạy đang bị chương trình khác giữ (diệt virus, đồng bộ) thì nút chạy và danh sách lượt chạy báo "File đang được dùng, thử lại sau": chờ một lát rồi bấm lại; trigger tự chờ lượt sau. File lịch sử bị hỏng thì app giữ nó lại thành `flow-runs.json.bad` và bắt đầu lịch sử mới; mỗi workflow có khối Đăng bài nhận một dòng "Không đọc được lịch sử chạy cũ (file …). Không còn biết lượt chạy trước đã xếp lịch đăng bài hay chưa: xem Lịch đăng trước khi chạy lại để tránh đăng trùng.", và lần bấm chạy kế tiếp được hỏi trước như trên.

Workflow chỉ có node video chạy như trước. Thêm bất kỳ node nào dưới đây thì workflow chạy **trên máy chủ** (đóng trình duyệt vẫn chạy, app phải đang mở) và có **Lịch sử chạy** ghi kết quả từng node:

| Nhóm | Node |
|---|---|
| Trigger | bấm chạy (kèm JSON mẫu), lịch (mỗi N phút hoặc mỗi ngày lúc HH:MM), webhook, file mới trong thư mục |
| Xử lý dữ liệu | Điều kiện (IF, hai cổng ra đúng/sai), Đặt giá trị, Chờ, Gọi HTTP, Đọc trang web, Hỏi AI, Đổi giọng |
| Gửi đi | Đăng mạng xã hội, Gửi tin nhắn bot (Telegram/Discord), Ghi file |

- Ô nào cũng dùng được `{{tên}}` để lấy dữ liệu bước trước (`{{title}}`, `{{json.price}}`, `{{video}}`, `{{date}}`). Chỉ là thay chữ, không chạy mã.
- **Bật trigger** thì lịch, webhook và thư mục mới hoạt động. File có sẵn trong thư mục không bị xử lý.
- **Trigger: lịch** không chạy hai lần cho cùng một giờ, kể cả khi đồng hồ máy bị chỉnh lùi hay trong đêm đổi giờ có một giờ lặp lại. Sửa lịch "mỗi ngày lúc HH:MM" sang một giờ đã qua trong ngày thì lịch chờ tới ngày mai. Đến giờ mà workflow đang có quá nhiều lượt chờ thì lượt đó chạy khi có chỗ. Lượt đã chạy cũng không chạy lại khi file `flow-state.json` quay về bản cũ (thư mục dữ liệu trong thư mục đồng bộ, bản chép được đặt lại): app ghi thêm lần chạy cuối ở một thư mục riêng ngoài thư mục dữ liệu.
- **Trigger: file mới** (file mới trong thư mục): mỗi file chạy một lần. File vắng mặt một lượt quét rồi quay lại không chạy lại; file đã xoá được quên sau một ngày. App ghi dấu "đã thấy" xuống đĩa (`flow-state.json`) rồi mới chạy: không ghi được thì chưa chạy gì, **Lịch sử chạy** ghi lý do một lần, và file được chạy khi ghi được. Workflow đang có quá nhiều lượt chờ thì file mới chưa được đánh dấu "đã thấy" và được chạy ở lượt quét sau, khi có chỗ. App nhớ nội dung của từng file đã chạy: file bị chương trình đồng bộ (OneDrive…) chạm vào mà nội dung không đổi thì không chạy và đăng lại; cùng nội dung dưới tên khác (bản chép, file đổi tên) thì không chạy, **Lịch sử chạy** báo một lần "File … giống hệt file … đã chạy ở thư mục này nên không chạy lại (để không đăng trùng)."; file đổi nội dung thì chạy như file mới. File có tên giống file kết quả (ví dụ `clip.vi.mp4` khi workflow dịch sang tiếng Việt) không được chạy; nếu cạnh nó không có file gốc cùng tên, **Lịch sử chạy** báo một lần "File … có tên giống file kết quả của workflow…" (không báo lại mỗi lần mở app). Đổi tên file nếu muốn chạy nó. Tắt rồi bật lại workflow thì mọi file đang có được coi là đã thấy. Nội dung của các file đã chạy cũng được ghi ngoài thư mục dữ liệu, nên file đã chạy không chạy lại khi `flow-state.json` quay về bản cũ, bị xoá hay bị hỏng (file hỏng được giữ thành `flow-state.json.bad`); sau khi file đó bị xoá hay hỏng, mọi file đang có trong thư mục được coi là đã thấy, kể cả file đến trong lúc app đóng: muốn chạy file như vậy thì chép nó ra rồi thả lại dưới tên khác. File không thật sự là video mà vào chuỗi dịch thì lượt chạy lỗi với "Loại file không được hỗ trợ". File đã chạy ở bản trước 2.0 mà bị chạm vào trước khi app kịp đọc nội dung của nó được nhận ra theo tên và dung lượng, không chạy lại; file chỉ nằm trên đám mây (OneDrive) không bị tải về chỉ để đọc nội dung. **Vì app nhận file theo nội dung, file cờ rỗng (0 byte) chỉ kích hoạt workflow một lần**: ghi vào file cờ một nội dung khác mỗi lần, ví dụ ngày giờ.
- Chuỗi video trên máy chủ cần **Nguồn: file trên máy** hoặc **Nguồn: link**; để trống thì lấy `{{path}}` hoặc `{{url}}`.
- **Trigger: webhook** chỉ gọi được từ máy này. Địa chỉ chứa mã bí mật.
- **Hỏi AI** dùng tài khoản AI đang chọn ở Hệ thống → Dịch & xuất file. **Gửi tin nhắn bot** chỉ tới admin, người đã cho phép hoặc kênh của bot.
- **Gọi HTTP** mặc định chỉ tới địa chỉ công khai; muốn gọi máy/mạng nội bộ phải tick ô cho phép. **Ghi file** chỉ ghi vào thư mục Export.
- **Từ 2.0**, giá trị `{{…}}` điền vào địa chỉ của **Gọi HTTP** và **Đọc trang web** (phần sau tên máy) được mã hoá kiểu `%XX`, nên một tiêu đề có `&`, `?` hay `#` không thêm hoặc cắt được tham số. Ô địa chỉ chỉ gồm đúng một `{{…}}` (ví dụ `{{url}}`) thì giá trị vẫn giữ nguyên. Workflow nào cố ý điền nguyên một đoạn truy vấn (ví dụ `{{query}}` chứa `a=1&b=2`) thì cần sửa lại: viết từng tham số ra địa chỉ, mỗi giá trị một `{{…}}`.
- **Gọi HTTP không đi theo chuyển hướng (từ 2.0)**, để key hay token ở ô header chỉ đi tới đúng máy chủ mà khối ghi. Máy chủ trả 301, 302… thì đó là kết quả của khối: `{{status}}` là mã đó, `{{location}}` là địa chỉ mới. Lưu ý: khi đó lượt chạy vẫn báo "ok" nhưng các khối sau nhận dữ liệu trống. Hãy viết thẳng địa chỉ cuối cùng vào khối, hoặc thêm khối **Điều kiện** kiểm `{{status}}`.
- **Giá trị `{{…}}` không được đổi máy chủ của Gọi HTTP**: địa chỉ đã viết tên máy chủ (`https://api.example.com{{path}}`) mà giá trị điền vào làm yêu cầu đi tới máy chủ khác thì khối không gửi gì và báo "Giá trị điền vào địa chỉ làm đổi máy chủ được gọi: không gửi gì.". Trong tên máy chủ, `{{…}}` chỉ dùng được làm trọn các tên đứng trước tên miền (`{{shop}}.example.com`); không dùng được ở giữa một tên (`api-{{region}}.example.com`), ở phần cổng hay phần mật khẩu. Địa chỉ bắt đầu bằng `{{…}}` (`{{url}}`, `{{base}}/items`) hoặc tên máy chủ gồm toàn `{{…}}` thì đi tới nơi dữ liệu chỉ, kèm cả header: chỉ viết như vậy với dữ liệu bạn tin. Đừng lưu khoá API trong khối HTTP có địa chỉ bắt đầu bằng ô giá trị: khoá ở ô header sẽ đi tới đúng máy chủ mà giá trị trỏ tới.
- Workflow nhập từ file JSON hoặc backup luôn ở trạng thái tắt. Header gọi HTTP (có thể chứa token) được lưu cùng workflow trên máy này. Khi **xuất** một workflow ra JSON, mã webhook và header bị bỏ trống; trong bản sao lưu, chúng chỉ đi theo khi xuất có mật khẩu (xem **Sao lưu và chuyển máy**).
- Không có node chạy mã/lệnh, để một file workflow lạ không chạy được lệnh trên máy bạn.

**Node Đổi khung** (nhóm Xử lý dữ liệu): đổi video sang **Khung đích** 9:16 (1080×1920), 1:1, 16:9 hoặc 4:5 theo kiểu **Cắt giữa**, nền mờ hoặc **Thêm viền** (chọn màu). Để trống ô file thì lấy `{{video}}` của bước trước. Cắt giữa mà phải phóng hình quá 2 lần thì app tự dùng nền mờ. Kết quả ở thư mục xuất, mục `reframe`, không ghi đè file cũ. Có node này thì workflow chạy trên máy chủ.

**Mẫu** (ô **✨ Mẫu** ở thanh trên): **Dịch + phụ đề** và **Từ link đến bài đăng** (nguồn link → dịch → lồng tiếng → xuất → đổi khung nền mờ → đăng mạng xã hội). Chọn mẫu sẽ thay đồ thị đang mở. Mẫu không có trigger và khối đăng bài chưa tick nền tảng nào, YouTube ở chế độ Riêng tư: không có gì được đăng cho tới khi bạn chọn nơi đăng và bấm chạy.

### Theo dõi kênh
**Tự động & AI → Theo dõi kênh**: app kiểm tra kênh hoặc danh sách phát (YouTube, Bilibili… những gì yt-dlp đọc được) theo lịch và liệt kê video mới. Khác với **Thư mục theo dõi** (theo dõi một thư mục trên máy).

1. Dán **Link kênh hoặc danh sách phát**. Link kênh YouTube được hiểu là tab Video của kênh.
2. Chọn **Kiểm tra mỗi (phút)** (ít nhất 30 phút, nhiều nhất 7 ngày) và **Với video mới**: **Chỉ liệt kê**, **Tự tải về**, hoặc **Chạy workflow: …** (workflow cần một node trigger; video mới vào workflow với `{{url}}`, `{{title}}`, `{{channel}}`, `{{channel_url}}`).
3. Bấm **Thêm kênh**. Trong bảng có thể đổi lịch, đổi việc, tắt/bật, **Kiểm tra ngay** (cách nhau ít nhất 1 phút), **Xoá**. Lần **Kiểm tra ngay** cũng tính là một lần kiểm: lịch tự động đếm lại từ lúc đó.

Từ 2.0.1, mỗi kênh có công tắc **"Phần sau dấu # trong địa chỉ video là một video khác"** (mặc định tắt): bật cho các nguồn tin mà hai video chỉ khác nhau ở phần sau dấu `#` (mặc định phần đó bị bỏ qua khi so video). Lần kiểm tra đầu chỉ ghi nhận video đang có, không làm gì với chúng. Sau đó video mới hiện ở thẻ **Video mới từ các kênh** với nút **Tải về** và **Dịch video này**. Mỗi lần kiểm tra chỉ tự làm việc đã chọn với tối đa 3 video; video còn lại vẫn nằm trong danh sách. Tối đa 50 kênh; một link chỉ thêm được một lần: link chỉ khác ở phần theo dõi mà nút Chia sẻ thêm vào (`utm_…`, `fbclid`, `gclid`; với YouTube thêm `si`, `feature`, `pp`) cũng bị từ chối vì kênh đã có trong danh sách. Video của một nguồn tin (RSS) không thành video mới khi link của nó được gắn thêm phần theo dõi như vậy; hai link chỉ khác nhau ở phần sau dấu `#` được tính là một video. Kiểm tra lỗi liên tiếp thì app giãn lịch (tối đa một ngày). App phải đang mở. **Chỉ tải video bạn có quyền dùng.**

## Giọng
- **Tạo giọng**: tạo (train) giọng từ bản ghi âm, thu âm ngay trên trang (cần cho phép micro), hoặc video có một người nói. Kết quả dùng với XTTS (không hỗ trợ tiếng Việt) hoặc VieNeu (tiếng Việt).

**Chọn engine nhân bản giọng.** Giọng đã train hoặc file mẫu được đọc bằng một trong hai engine, chọn ở ô **Engine** (trang Video), ở node lồng tiếng của Workflow, ở trang Đọc kịch bản và ở ô giọng của từng người nói:
- **XTTS**: nhiều ngôn ngữ, không có tiếng Việt; giấy phép phi thương mại (CPML).
- **VieNeu-TTS**: đọc tiếng Việt. VieNeu-TTS ghi mã và model theo Apache-2.0, gói `sea-g2p` nó cần cũng ghi Apache-2.0 (mã); giấy phép các bộ từ điển đóng kèm trong `sea-g2p` chưa tìm thấy và giấy phép các gói phụ khác chưa kiểm hết, nên nếu bạn dùng để kiếm tiền, hãy tự kiểm lại. Là phần tải thêm: khoảng 32 MB, lần dùng đầu thêm model khoảng 610 MB.
- Ở trang Video, chưa chọn engine nhân bản mà chọn một giọng đã train: app dùng VieNeu nếu ngôn ngữ đích là tiếng Việt và VieNeu đã tải, còn lại dùng XTTS. Chọn rõ một engine thì app giữ đúng engine đó. Dòng lệnh: `--tts clone` theo cùng quy tắc. Node lồng tiếng của Workflow trong trường hợp này dùng XTTS, kể cả khi đích là tiếng Việt (muốn VieNeu thì chọn rõ VieNeu ở node); ở trang Đọc kịch bản bạn tự chọn "XTTS · …" hay "VieNeu · …".
- Chỉ nhân bản giọng của người đã đồng ý, không dùng để mạo danh. VieNeu mới được thử bằng số đo, chưa có ai nghe kỹ chất lượng; một lần đo trên CPU khi máy đang bận cho thấy chậm hơn Piper khoảng 3 lần (chưa đo lại khi máy rảnh).
- File mẫu giọng, bản chép lời và hồ sơ của một giọng đã train chỉ tải được trên chính máy chạy app (một bản ghi mẫu là đủ để nhân bản giọng của bạn). Thiết bị khác trong mạng vẫn chọn được giọng theo tên.
- **Thư viện giọng**: nghe thử và tải giọng Piper (có tiếng Việt), sửa/xoá, hoặc chép tay `.onnx` + `.onnx.json` vào `models/voices`.

## Đổi giọng
Phần tuỳ chọn khi cài đặt (**Đổi giọng**). Chạy hoàn toàn trên máy, không mở cửa sổ riêng.

- **Đổi giọng trực tiếp**: chọn micro và nơi phát ra, chọn giọng mẫu hoặc chỉnh cao độ, âm sắc, auto-tune, vang rồi bấm **Bắt đầu đổi giọng**. Để người khác (Discord, Zalo, game) nghe được cần micro ảo VB-Cable: tải từ vb-audio.com, giải nén, chọn thư mục ở mục **Micro ảo** rồi bấm **Cài micro ảo** (hỏi quyền quản trị) và khởi động lại máy. Chọn “Phát ra” là CABLE Input, còn trong phần mềm gọi chọn micro CABLE Output.
- **Giọng AI (RVC v2)**: tải model nền một lần (378 MB), rồi nhập file `.onnx` (trễ khoảng 1 giây). Chỉ dùng giọng bạn có quyền dùng, không dùng để mạo danh người khác.
- **Âm thanh và phím tắt**: đổi giọng cho file âm thanh/video (kết quả ở thư mục xuất, mục `voice`; từ 2.0 video ra `.mp4`, kể cả video `.webm`, âm thanh ra `.wav`; file trùng tên được đặt tên mới, không ghi đè), bảng âm thanh, và phím tắt toàn hệ thống cho giọng mẫu, bật/tắt đổi giọng, từng âm thanh.
- **Ở chỗ khác**: tuỳ chọn **Đổi giọng khi đọc** khi lồng tiếng video; node **Đổi giọng** trong Workflow; ở **Dịch giọng nói** có thể đọc bản dịch ra micro ảo.

## Đăng bài
Nền tảng, lịch đăng, link affiliate, thu thập dữ liệu: xem [Đăng bài, affiliate, thu thập dữ liệu](dang-bai-va-du-lieu.md). Các trang trong nhóm này chỉ dùng được trên chính máy chạy app. Phần dưới là các chức năng thêm ở 2.0, **chưa thử với tài khoản hay nền tảng thật**.

### Nội dung theo nền tảng và dòng công bố (Lịch đăng)
Trong **Lịch đăng**, mở **Nội dung riêng cho từng nền tảng**, bấm **Gợi ý nội dung cho từng nền tảng** (cần chọn một video làm trong app). Không có AI thì app lấy tiêu đề, nội dung và hashtag từ phụ đề; có tài khoản AI thì chọn được **Ngôn ngữ của nội dung** và nhờ AI viết, AI lỗi thì dùng bản tự làm. Sửa tiêu đề và mô tả từng nền tảng; bộ đếm hiện đỏ khi quá giới hạn và bài quá giới hạn không lên lịch được.

| Nền tảng | Tiêu đề | Nội dung | Hashtag | Link bấm được |
|---|---|---|---|---|
| YouTube | 100 | 5000 byte | 15 | có |
| Facebook Page | 100 (chưa xác nhận) | 5000 (chưa xác nhận) | 5 (chưa xác nhận) | có |
| Instagram | không có, tiêu đề lên dòng đầu | 2200 | 5 (chưa xác nhận) | không |
| Threads | không có, tiêu đề lên dòng đầu | 500 | 1 | có |

**Dòng công bố tiếp thị liên kết**: khi mô tả hoặc bình luận có link do app tạo (chèn ở trang này hoặc dựng từ mẫu affiliate) và ô **Thêm dòng công bố tiếp thị liên kết** đang tick (mặc định tick), app thêm một lần ở cuối mô tả câu "Bài viết có chứa liên kết tiếp thị liên kết, người đăng có thể nhận hoa hồng khi bạn mua hàng qua link." (kèm `#ad` nếu nền tảng dùng hashtag và còn chỗ). Sửa câu ở **Nội dung dòng công bố (nhớ cho lần sau)**. Dòng công bố không vừa giới hạn thì bài bị từ chối, không cắt bớt.

### Lịch nội dung
**Đăng bài → Lịch nội dung**: lưới tháng hoặc tuần các bài đã hẹn và đã đăng của mọi tài khoản, lọc theo nền tảng và trạng thái, giờ theo múi giờ máy. Kéo một bài đã hẹn sang ngày khác (giữ giờ), hoặc bấm ngày → **Đổi giờ** → **Lưu**. Chỉ bài đang hẹn mới đổi được, không đổi về quá khứ. **Thêm bài vào ngày này** mở Lịch đăng lúc 09:00 ngày đó. Lịch ghi chú (không chặn đăng) khi hai bài cùng nền tảng cách nhau không quá 30 phút, hoặc nền tảng hay đăng bỗng có ngày trống. Trang này không đăng hay xoá gì; app vẫn phải mở vào giờ đăng.

### Kết nối tài khoản: giữ đăng nhập
Trang **Kết nối tài khoản** hiện tình trạng đăng nhập từng nền tảng và nút **Làm mới ngay**. App tự làm mới token YouTube và Threads trước khi hết hạn, và kiểm token Trang Facebook/Instagram mỗi ngày (khoảng 10 phút xem một lần, chỉ khi app mở). Nền tảng từ chối token thì tài khoản được đánh dấu cần kết nối lại; app không xoá gì, bạn tự bấm kết nối lại.

Dưới mỗi nền tảng có một khối nhỏ: **Đang giữ đăng nhập** (kèm số ngày token hiện tại còn lại, hoặc "token của Page không có hạn, app kiểm tra mỗi ngày"), **Cần kết nối lại (mã: …)**, hoặc **Hết hạn sau N ngày (nền tảng này buộc kết nối lại)**; lần làm mới/kiểm tra thành công gần nhất; và giờ thử lại nếu chưa liên lạc được nền tảng (mất mạng thì app giữ token cũ và thử lại sau, giãn dần). Token Threads mới cấp chưa đủ 24 giờ thì app chưa làm mới. Khối này không bao giờ hiện token.

**Cảnh báo trên bài đã hẹn**: ở **Lịch đăng** và **Lịch nội dung**, bài đang hẹn có dòng cảnh báo khi tài khoản của nó đã cần kết nối lại ("bài này chưa đăng được") hoặc khi đăng nhập sẽ hết hạn trước giờ đăng mà app không gia hạn được. Cạnh dòng đó có nút **Kết nối tài khoản**.

**Đăng lại bài lỗi**: ở danh sách bài của **Lịch đăng**, bài lỗi hoặc bị lỡ giờ có nút **Đăng ngay**; bài đã đăng mà bình luận đầu tiên lỗi có nút **Gửi lại bình luận**. Nếu lỗi là **"Không rõ đã đăng được chưa"** (mất mạng ở bước cuối) hoặc **"App tắt giữa lúc đăng"**, bài hay bình luận có thể đã lên rồi. Khi đó app hỏi lại trước, kèm nền tảng, tiêu đề và link: hãy mở trang của nền tảng kiểm tra, chỉ bấm đồng ý khi chắc bài chưa có, để tránh đăng trùng. App không bao giờ tự gửi lại những bài này. Nếu bài đã được gửi lại (từ tab khác, cửa sổ Rust hay bot) sau lúc trang của bạn đọc danh sách, lần đồng ý của bạn bị từ chối: tải lại danh sách và kiểm tra trên trang của nền tảng trước. Bài đã đăng mà bình luận lỗi, khi lấy từ bản sao lưu, cũng phải đồng ý như vậy mới gửi lại bình luận. Bài hay bình luận lỗi để lại từ bản 1.x, và bài đã gửi đi mà danh sách bài sau đó quay về bản cũ (thư mục dữ liệu trong OneDrive, vừa khôi phục bản sao lưu), cũng thành "không rõ đã đăng được chưa". Bình luận không rõ kết quả chỉ được gửi lại sau khi bạn xác nhận. Bấm **Gửi lại bình luận** rồi app tắt trước khi nền tảng trả lời thì lần mở sau bình luận đó cũng thành "kiểm tra trên trang": app hỏi trước khi gửi lần nữa. Bài đang có một bình luận trên đường gửi thì bình luận khác cho bài đó bị từ chối ("Bình luận đang được gửi"): chờ một lát, tải lại danh sách rồi xem kết quả. App báo "Chưa ghi được file trạng thái trên máy này nên bài chưa được xếp lại. Thử lại sau." thì bài chưa được gửi: chờ một lát rồi bấm lại; vẫn báo thì kiểm tra ổ đĩa còn chỗ trống.

**Bài đã có trong lịch đăng**: bấm **Lên lịch** cho một bài cùng nền tảng, cùng video và cùng tiêu đề với một bài đã xếp cách đó không quá 10 phút (có thể do bấm hai lần hay lên lịch ở tab khác), app báo "Bài này đã có trong lịch đăng: …" kèm tên bài và giờ của nó, rồi hỏi có lên lịch thêm một bài nữa không. Chọn Huỷ nếu bạn không định đăng hai lần. Đường dẫn video viết khác (dấu `/` hay `\`, chữ hoa thường) và tiêu đề chỉ khác dấu cách vẫn tính là cùng một bài; tiêu đề khác chữ hoa thường là tiêu đề khác. Dời một bài ở **Lịch nội dung** sang đúng giờ của chính bài đó thì app hỏi "Vẫn dời bài sang giờ này?". Lên lịch nhiều nền tảng là tất cả hoặc không: mô tả quá giới hạn của một nền tảng ("Mô tả cho … tối đa … ký tự") thì không nền tảng nào được thêm; rút gọn mô tả hoặc viết mô tả riêng cho nền tảng đó rồi bấm lại.

Workflow chạy tự động (lịch, webhook, file mới, theo dõi kênh) không có ai để hỏi: bài đã có trong lịch đăng như trên thì khối **Đăng mạng xã hội** báo lỗi "Bài này đã có trong lịch đăng: …" và không thêm bài. Với Threads, bài cùng tiêu đề nhưng khác nội dung vẫn được xếp. Bấm **Chạy workflow** bằng tay (hay lệnh bot `!run`, `!retry`) thì bài vẫn được xếp. Nhập từ Excel cũng không hỏi được (xem **Nhập, xuất Excel**).

**Instagram báo đã đăng trước khi app đăng**, hoặc nền tảng trả lời yêu cầu đăng bài hay bình luận đầu bằng một lệnh chuyển hướng (301, 302, 303): app coi là **"Không rõ đã đăng được chưa"** và hỏi bạn trước khi gửi lại, như ở trên. Thư mục dữ liệu bị di chuyển hay đổi tên thì app vẫn nhớ bài nào đã gửi, nên không đăng lần thứ hai.

**Máy khác dùng cùng thư mục dữ liệu**: **Lịch đăng** và **Lịch nội dung** hiện cảnh báo "Máy … cũng đang mở app với thư mục dữ liệu này…" khi trong 10 phút gần đây một máy khác đã mở app với cùng thư mục dữ liệu (thường là thư mục trong OneDrive hay thư mục dùng chung). Hai máy cùng chạy lịch có thể đăng một bài hai lần: chỉ để app mở trên một máy. Đây chỉ là cảnh báo, app vẫn đăng như bình thường.

### Số liệu bài đăng
**Đăng bài → Số liệu bài đăng**: lượt xem, thích, bình luận, chia sẻ của bài **do app đăng**, trong 30 ngày sau khi đăng. YouTube (không có lượt chia sẻ), Facebook, Instagram, Threads; lượt xem của Facebook/Instagram/Threads cần quyền đọc số liệu khi kết nối. TikTok, Shopee không có. App đọc mỗi bài khoảng 4 giờ một lần khi đang mở; **Cập nhật ngay** cách nhau ít nhất 5 phút. Bảng **Giờ đăng tốt** so lượt xem sau khoảng 24 giờ theo thứ và giờ đăng, cần ít nhất 10 bài. Tắt bằng công tắc **Tự đọc số liệu**. Chỉ đọc, không đăng hay xoá gì trên nền tảng.

### Sổ sản phẩm
**Đăng bài → Affiliate → Sổ sản phẩm**: lưu sản phẩm (tên, link, shop/mạng bán, nhãn, giá, % hoa hồng, ghi chú), xem các link theo dõi đã tạo, nhập báo cáo của mạng affiliate và ghép theo mã theo dõi (sub id).

1. **Lưu sản phẩm** ở thẻ Sổ sản phẩm.
2. Link theo dõi được tạo ở ô chèn link của **Lịch đăng** ("Sản phẩm trong sổ"); cần một mẫu link affiliate đã lưu. App tự sinh mã theo dõi 8 ký tự hoặc dùng mã bạn gõ; mã đã dùng cho sản phẩm hoặc bài khác bị từ chối.
3. **Nhập báo cáo của mạng affiliate**: gõ tên mạng, đường dẫn file CSV trên máy (`.csv`, `.tsv`, `.txt`, tối đa 20 MB) → **Đọc file** → chọn cột cho mã theo dõi, click, số đơn, hoa hồng, ngày, sản phẩm → **Nhập vào sổ**. Nhập lại cùng file không cộng trùng.
4. **Kết quả**: theo khoảng ngày, theo sản phẩm hoặc theo bài (click, đơn, hoa hồng, chuyển đổi); dòng không khớp mã nào liệt kê riêng.

App không gọi tới mạng affiliate; số liệu chỉ từ file bạn nhập. Xoá sản phẩm không xoá link đã tạo.

### Link affiliate
Như trước (xem [tài liệu đăng bài](dang-bai-va-du-lieu.md)).

### Video sản phẩm
**Đăng bài → Affiliate → Video sản phẩm**: ghép 2–12 ảnh sản phẩm thành video có chữ, giọng đọc và nhạc, bằng ffmpeg trên máy (không dùng AI tạo ảnh hay chữ).

1. **Ảnh sản phẩm**: **Thêm ảnh từ máy** (JPG, PNG, WEBP, GIF, BMP, mỗi ảnh tối đa 15 MB) hoặc dán link trang sản phẩm rồi **Lấy ảnh** (app đọc trang, lấy ảnh và điền sẵn tiêu đề, mô tả; trang nội bộ bị từ chối). Sắp xếp, bỏ ảnh.
2. **Lời giới thiệu**: tiêu đề và các dòng ngắn, mỗi dòng một ảnh (200 ký tự mỗi dòng, 3000 tổng).
3. **Giọng đọc và nhạc**: không giọng, giọng Windows hoặc Piper; ngôn ngữ đọc; số giây mỗi ảnh (1.5–10, khi không có giọng); **Định dạng** dọc 9:16, vuông 1:1, ngang 16:9; nhạc nền tuỳ chọn (tối đa 50 MB).
4. **Tạo video**: thành một việc trong Công việc, kết quả `video-san-pham.mp4`. Chỉ dùng ảnh và nhạc bạn có quyền dùng.

### Trang link (link in bio)
**Đăng bài → Affiliate → Trang link**: dựng một trang `index.html` tĩnh gồm tiêu đề, giới thiệu, ảnh đại diện và tối đa 100 link (thêm tay hoặc **Chọn từ sổ sản phẩm**), bốn kiểu giao diện và màu nhấn (có gợi ý độ tương phản). Dòng thông báo link tiếp thị liên kết bật sẵn. **Lưu trang** giữ bản sửa; **Lưu ra thư mục** ghi `bio/index.html` trong thư mục xuất; **Tải index.html** tải về. App không lưu trữ trang trên mạng: bạn tự đưa file lên nơi lưu trữ web của mình. Trang không có script, link chỉ http/https.

### Sổ thu chi
**Đăng bài → Affiliate → Sổ thu chi**: ghi khoản thu, chi theo ngày, kênh/tài khoản, hạng mục (hoa hồng affiliate, quảng cáo nền tảng, tài trợ, công cụ…), đơn vị tiền (mặc định VND). Tổng theo tháng và theo kênh; mỗi đơn vị tiền cộng riêng, **không quy đổi**, không tính thuế. **Xuất CSV** (theo bộ lọc) và **Nhập CSV của ứng dụng** (chỉ nhận đúng định dạng app xuất; một dòng sai thì không nhập gì; tối đa 5000 dòng mỗi lần).

Cách đọc số tiền:
- Khi nhập CSV, số viết như app xuất (chỉ chữ số, có thể thêm dấu chấm và 1–4 chữ số lẻ) được đọc đúng như vậy: `1.000` là 1, `12.5` là 12,5.
- Các cách viết khác được hiểu là có dấu phân cách hàng nghìn khi: cùng một dấu xuất hiện nhiều lần (`1.234.567`, `1,234,567`), hoặc chỉ có một dấu phẩy, sau nó đúng 3 chữ số và trước nó 1–3 chữ số không bắt đầu bằng 0 (`1,234` là 1234). Có cả dấu chấm lẫn dấu phẩy thì dấu đứng sau là dấu thập phân (`1,234,567.50`, `1.234,5`). Còn lại thì dấu duy nhất là dấu thập phân (`12,5` là 12,5).
- Khi gõ tay trong ô số tiền, `1.000` và `1,000` là một nghìn.
- Số phải lớn hơn 0, tối đa 12 chữ số phần nguyên và 4 chữ số lẻ; khoảng trắng bị bỏ qua (`1 234 567` là 1234567).

## Nhập, xuất Excel
Có ở bốn trang: **Sổ thu chi**, **Sổ sản phẩm**, **Lịch nội dung** (bài đăng) và **Theo dõi kênh**. Chỉ nhận file `.xlsx`. Chức năng mới ở 2.0. File xuất ra mới được mở thử một lần bằng Excel; chưa thử LibreOffice hay Google Sheets. Chưa có bảng xem và sửa Excel ngay trong app (dự kiến bản 2.0.1).

Ba mục, nằm trong khung đầu của mỗi trang (cạnh phần nhập tay, phía trên danh sách):
- **Xuất Excel**: tải về toàn bộ danh sách đang có (`ledger.xlsx`, `products.xlsx`, `posts.xlsx`, `channels.xlsx`). Tiêu đề cột theo ngôn ngữ giao diện (Việt, Anh, Trung).
- **Tải file mẫu**: file có sẵn dòng tiêu đề và hai dòng mẫu (`…-mau.xlsx`). Dòng mẫu chỉ để xem cách điền: phải sửa hoặc xoá. Dòng mẫu còn nguyên (còn tên, link hay ghi chú mẫu) bị từ chối khi nhập, dù các ô khác đã sửa.
- **Nhập từ Excel**: chọn một file `.xlsx`, app nhập ngay và báo kết quả: số dòng đã thêm, số dòng đã có nên bỏ qua, số dòng bị từ chối. Dòng bị từ chối được liệt kê theo **số dòng trong Excel** kèm lý do (20 dòng đầu, còn lại chỉ đếm).

Cửa sổ Rust có cùng ba nút này ở bốn trang trên; hộp chọn file của nó không lọc riêng file `.xlsx`, hãy tự chọn đúng file.

**Khi nhập:**
- Dòng đầu là tiêu đề. App tìm cột theo tên (tiếng Việt, Anh, Trung, hoặc mã cột), không phân biệt hoa thường; cột lạ bị bỏ qua. Thiếu cột bắt buộc thì cả file bị từ chối.
- Mỗi dòng qua đúng các bước kiểm như khi gõ tay trên trang. Dòng sai bị từ chối kèm lý do; các dòng đúng vẫn được thêm. Muốn sửa dòng bị từ chối: sửa trong Excel rồi nhập lại cả file, các dòng đã vào sẽ được bỏ qua.
- Dòng đã có trong app thì bỏ qua, không thêm lần hai: nhập lại cùng một file không tạo bản trùng.
- **App không nhập gì bạn không nhìn thấy trong Excel.** Dòng đang ẩn (kể cả dòng bị bộ lọc ẩn hay nhóm đang gập) hoặc dòng thấp gần bằng không mà có dữ liệu làm cả file bị từ chối, kèm số dòng. Cột app cần nhập mà đang ẩn, hẹp gần bằng không, hay có định dạng số không hiện gì (`;;;`) cũng làm file bị từ chối, kèm tên cột; cột phụ đang ẩn mà app không dùng thì không sao. Hãy hiện lại (bỏ bộ lọc) hoặc xoá các dòng, cột đó, lưu lại rồi nhập. File lưu với tuỳ chọn ẩn các dòng trống vẫn đọc được các dòng đang hiện. App chưa nhận ra chữ trắng trên nền trắng hay ảnh đè lên ô: hãy tự xem lại file trước khi nhập.
- Giới hạn: file tối đa 10 MB, tối đa 5000 dòng mỗi lần. Chỉ đọc trang tính đầu tiên đang hiện (trang bị ẩn được bỏ qua). Không nhận file có macro (`.xlsm`), file có mật khẩu, hay file `.xls` cũ: hãy lưu lại thành `.xlsx` thường. File lưu kiểu "Strict Open XML" cũng đọc được. Ô công thức được đọc theo giá trị Excel đã tính sẵn; ô công thức chưa từng được tính (file do chương trình khác tạo, chưa mở và lưu bằng Excel) làm cả file bị từ chối kèm tên ô: mở file bằng Excel, lưu lại rồi nhập. Ô lỗi (`#N/A`, `#DIV/0!`) được đọc đúng như Excel hiện. Thiếu cột bắt buộc thì app báo tên cột theo ngôn ngữ giao diện.

Các cột:

| Trang | Bắt buộc | Không bắt buộc | Thế nào là "đã có" |
|---|---|---|---|
| Sổ thu chi | Ngày, Loại (`thu`/`chi`), Số tiền, Tiền tệ | Kênh, Hạng mục, Ghi chú | mọi ô giống hệt một khoản đã có |
| Sổ sản phẩm | Tên sản phẩm | Link sản phẩm, Cửa hàng, Giá, Hoa hồng (%), Ghi chú, Thẻ (cách nhau bằng dấu phẩy) | cùng tên, link và cửa hàng |
| Lịch nội dung | Nền tảng, Giờ đăng, Tiêu đề | Mô tả, Video (mã job, hoặc đường dẫn file nằm trong thư mục nhập, thư mục xuất hay thư mục dữ liệu của app), Link video (Threads), Bình luận, Quyền xem, Nội dung AI (`có`/`không`, để trống là `có` như trang Lịch đăng), Dành cho trẻ em (`có`/`không`, để trống là `không`) | cùng nền tảng, tiêu đề và phút đăng |
| Theo dõi kênh | Link kênh | Tên, Kiểm tra mỗi (phút), Việc làm với video mới (`tải về` hoặc để trống), Bật (khi nhập cột này bị bỏ qua, xem dưới) | cùng link |

Lưu ý:
- **Bài đăng chỉ được hẹn giờ, không bao giờ đăng ngay.** Dòng không có giờ đăng đọc được, hoặc giờ đã qua, bị từ chối. Giờ viết dạng `2027-01-31 09:00` (hoặc `31/1/2027 9:00`, hoặc ô ngày giờ của Excel). Giờ không ghi múi giờ được hiểu là **giờ của máy này**. Giờ 00:00 (nửa đêm) cũng được nhận. Một dòng có thể ghi nhiều nền tảng, cách nhau bằng dấu phẩy. Video ở đường dẫn ngoài các thư mục của app bị từ chối: chép file vào thư mục nhập hoặc xuất trước. Nhập xong, app ghi rõ số bài đã xếp lịch, lên những nền tảng nào, bài sớm nhất lúc mấy giờ và ở các dòng nào. Bài đã có ở Lịch đăng với tiêu đề chỉ khác dấu cách không bị thêm lần hai. Dòng trùng một bài đã có ở Lịch đăng (cùng nền tảng, video và tiêu đề) mà giờ đăng cách bài đó không quá 10 phút (nhưng khác phút) bị từ chối kèm câu "Bài này đã có trong lịch đăng: …"; file không trả lời được câu hỏi "thêm một bài nữa?" như trang Lịch đăng. Muốn đăng thêm thì lên lịch tay ở trang Lịch đăng.
- **Hoa hồng**: gõ `10` cho 10%. Ô định dạng phần trăm trong Excel (hiện `10%`) được đọc đúng số đang hiện, tức là 10.
- **Số tiền, giá, hoa hồng**: chỉ nhận số. Số âm bị từ chối. Được có dấu chấm, dấu phẩy, dấu cách phân cách, và `đ`, `₫`, `VND`, `$` hay `%` ở cuối (`1.500.000đ`, `199,000 VND`). Số viết kèm chữ (`500k`, `1tr5`) hoặc ô ngày tháng nằm trong cột số bị từ chối kèm số dòng, app không đoán. Cách đọc dấu chấm, dấu phẩy như khi gõ trên trang (xem phần Sổ thu chi ở trên).
- **Ngày viết bằng chữ** (như `5/1/2027`): app quyết định thứ tự ngày/tháng một lần cho cả cột. Có ô mà phần thứ hai lớn hơn 12 (như `1/31/2027`) thì cả cột đọc tháng trước; có ô mà phần đầu lớn hơn 12 thì đọc ngày trước; không ô nào cho biết thì đọc ngày trước. Cột lẫn cả hai kiểu thì cả file bị từ chối: hãy viết lại một kiểu, hoặc dùng `2027-01-31`. Ô ngày của Excel (định dạng ngày) luôn đọc đúng.
- Kênh nhập vào **luôn ở trạng thái tắt** (từ 2.0, kể cả khi cột Bật ghi `có`): kiểm tra rồi bật từng kênh ở trang Theo dõi kênh. Kênh nhập vào theo cùng giới hạn như trang (dưới 30 phút được tự nâng lên 30 phút, tối đa 50 kênh).

## AI
Xem [AI bên thứ 3 và skill](ai-va-skill.md).

## Hệ thống
- **Hướng dẫn** (Trang chủ): chọn việc muốn làm rồi theo từng bước (16 bài): Dịch một video, Tải video từ nền tảng, Cắt clip ngắn và làm ảnh bìa, Lồng tiếng bằng giọng của tôi, Dịch truyện tranh, Đăng bài và gắn link affiliate, Lịch nội dung và số liệu, Sổ sản phẩm và hoa hồng, Video sản phẩm/trang link/sổ thu chi, Tạo workflow tự động, Theo dõi kênh, Tài khoản AI, Tải thêm thành phần, Sao lưu và chuyển máy, Cập nhật, Khi gặp lỗi. Phần lớn các bước có ảnh chụp màn hình, theo ngôn ngữ giao diện (Việt, Anh, Trung; ảnh nào chưa có bản dịch thì hiện bản tiếng Việt). Phần đầu trang của nhiều chức năng có link tới bài hướng dẫn của nó. Mở thẳng một bài bằng địa chỉ `#guide/<tên>`.
- **Công việc** (Trang chủ, trước đây là Lịch sử trong Hệ thống): các việc chạy lần lượt, có lọc; việc lỗi hiện nhãn đỏ kèm lý do; huỷ, xoá, tải lại kết quả. Nút **Huỷ** chỉ huỷ: việc vừa xong ngay trước lúc bấm thì được giữ nguyên, không bị xoá. Xoá một việc đúng lúc nó vừa xong thì việc đó vẫn bị xoá.
- **Hệ thống → Giao diện**: ngôn ngữ giao diện, chủ đề.
- **Hệ thống → Dịch & xuất file**: có dấu/không dấu (thẻ **Chữ dịch**), nhà cung cấp AI và tài khoản AI, bảng thuật ngữ (`từ trong bản dịch => từ bạn muốn`), tải sẵn model (dùng offline), **Quy cách xuất file** (thư mục con và tên file `{name} {lang} {type} {date} {time} {job}`).
- **Hệ thống → Module & chức năng**: tắt cả một module hoặc từng chức năng không dùng.
- **Hệ thống → Máy & dữ liệu → Thư mục**: đổi lại thư mục xuất, nhập đã chọn lúc cài (dùng ngay, không cần khởi động lại); tick để tự chép mọi kết quả vào thư mục xuất.
- **Thư mục dữ liệu** (`data/`, đổi bằng `VideoTranslator:DataDir`): **không để trong OneDrive, Google Drive hay Dropbox.** Chương trình đồng bộ có thể trả danh sách bài đăng về bản cũ; app nhận ra bài đã gửi đi và chuyển nó sang "kiểm tra trên trang" thay vì đăng lại (dấu này nằm trong một thư mục riêng của người dùng Windows, ngoài thư mục dữ liệu), nhưng hai máy cùng mở một thư mục dữ liệu vẫn có thể đăng một bài hai lần. Cũng đừng chạy một bản chép của thư mục dữ liệu song song với bản gốc: app coi hai bản cùng máy là cùng một nơi và có thể gửi trùng; muốn thử trên bản chép thì đóng app ở bản gốc trước. Mỗi thư mục dữ liệu chỉ chạy được một máy chủ: mở app lần nữa trên cùng thư mục (kể cả ở cổng khác) thì bản sau báo app đang chạy, mở trang của bản đang chạy rồi tự thoát; cửa sổ desktop cũng dùng chung máy chủ đang chạy đó, nhưng chỉ khi máy chủ ấy chạy trên chính máy này và trên cùng thư mục dữ liệu (máy chủ của thư mục dữ liệu khác đang chiếm cổng thì cửa sổ không nối vào). Di chuyển hay đổi tên thư mục dữ liệu thì app vẫn nhận ra bài đã gửi, nhờ file `local-state` trong thư mục dữ liệu; file này bị chương trình khác giữ lúc mở app thì app chờ khoảng 2 giây. Giới hạn: nếu nó bị giữ nhiều giây liền (đo trên một máy: từ khoảng 8 giây), đúng lúc thư mục vừa được di chuyển và danh sách bài là bản cũ, một bài đã đăng vẫn có thể bị đăng lại.
- **Mở app từ thiết bị khác trong mạng**: dùng địa chỉ IP hoặc tên của máy chạy app. Tên lạ bị chặn với câu "Tên máy chủ trong địa chỉ không phải của máy này…", để trang web lạ không lợi dụng được app. Bạn dùng một tên riêng (ví dụ tên đặt trên router) thì thêm tên đó vào `VideoTranslator:AllowedHosts` trong `settings.user.json` (nhiều tên cách nhau bằng dấu phẩy). Từ thiết bị khác, các trang dùng thư mục, tài khoản hay key của chủ máy (Lịch đăng, xuất video từ bản nháp, đọc thử…) báo "Chỉ dùng được trên chính máy chạy ứng dụng": làm việc đó trên chính máy chạy app. **Không đưa cổng chính của app (mặc định 5000) ra internet** bằng tunnel (cloudflared, ngrok) hay mở cổng trên router: khách từ internet có thể được coi là chính máy này và dùng được mọi thứ của chủ máy. Muốn cho người ngoài dùng thì bật **Cho người dùng từ xa** và chỉ đưa cổng của trang đó ra (xem mục đó ở trên). Các trường hợp bảo mật của 2.0 được liệt kê trong `docs/bao-mat-2.0.pdf`.

## Sự cố thường gặp
| Hiện tượng | Cách xử lý |
|---|---|
| Lỗi chứng chỉ khi tải model | Mạng đang kiểm tra HTTPS: app dùng kho chứng chỉ Windows, hãy cài chứng chỉ của mạng vào Windows |
| Không có giọng tiếng Việt khi lồng tiếng | Tải giọng Piper `vi_VN` ở Thư viện giọng, hoặc cài giọng Việt trong Windows |
| Không mở được hộp chọn file | Chỉ mở được trên chính máy chạy app; gõ đường dẫn trực tiếp |
| Chạy chậm | Dùng model `tiny`/`base`; có GPU NVIDIA thì app tự dùng |
| "Không đủ chỗ trống trên ổ đĩa" | Ổ chứa thư mục dữ liệu bị đầy khi tải hay xử lý. Xoá bớt file hay việc cũ, hoặc chuyển thư mục dữ liệu sang ổ khác, rồi chạy lại |
| "Loại file không được hỗ trợ" | App kiểm nội dung file chứ không chỉ đuôi tên: file không thật sự là video, âm thanh hay ảnh (ví dụ danh sách phát đặt tên `.mp4`, MP3 có quá nhiều dữ liệu lạ ở đầu) bị từ chối. Mở thử bằng trình phát, hoặc xuất lại bằng chương trình khác |
| Video chỉ có nhạc hoặc im lặng lỗi ở bước xuất ("Invalid data found…") | Không nhận ra lời nào nên file phụ đề trống, và chèn phụ đề lên video bị lỗi (lỗi đã biết, chưa sửa). Tắt chèn phụ đề lên video cho video như vậy |
| "Giá trị điền vào địa chỉ làm đổi máy chủ được gọi: không gửi gì." | Khối Gọi HTTP của Workflow: giá trị `{{…}}` làm địa chỉ trỏ sang máy chủ khác. Xem các gạch đầu dòng về **Gọi HTTP** ở phần Workflow |
| "File đang được dùng, thử lại sau" | Một file của app đang bị chương trình khác giữ (diệt virus, đồng bộ). Chờ một lát rồi bấm lại; chưa có gì bị ghi |
| "Không đọc được file âm thanh này." | File hỏng hoặc ghi tần số mẫu vô lý (0 Hz hay quá cao). Xuất lại bằng chương trình khác hoặc đổi sang WAV |
| "Thiết bị báo định dạng âm thanh không dùng được" | Micro hay loa (thường là thiết bị ảo) báo định dạng sai. Chọn thiết bị khác, hoặc đặt định dạng của thiết bị trong cài đặt âm thanh của Windows (ví dụ 48000 Hz) |
| "Ảnh … có quá nhiều điểm ảnh" | Ảnh trên 100 triệu điểm ảnh không dùng được cho video sản phẩm: thu nhỏ ảnh rồi thử lại |
| "Workflow này đang tắt…" ở Theo dõi kênh | Kênh gắn với một workflow đã tắt nên video mới không được xử lý. Bật workflow ở trang Workflow nếu muốn kênh tự chạy |
| "Tên máy chủ trong địa chỉ không phải của máy này…" | Xem **Mở app từ thiết bị khác trong mạng** ở trên |
