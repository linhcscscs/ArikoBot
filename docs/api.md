# API, dòng lệnh, cấu hình

API của bản ASP.NET. JSON nhận tên trường dạng `snake_case` cho job (`keep_bg`), dạng `camelCase` cho `social` và `crawl`.

Request thay đổi (không phải GET/HEAD) có `Origin` khác địa chỉ của app, hoặc không có `Origin` mà có `Referer` của trang khác, bị trả 403. Script không gửi hai header này không bị ảnh hưởng.

Request từ máy khác trong mạng phải gọi app bằng địa chỉ IP hay tên của chính máy này (tên máy, kèm `.local` hay đuôi DNS của mạng) hoặc một tên trong `VideoTranslator:AllowedHosts`; tên khác trong header `Host` bị trả 403, header `X-I18n-Code: HOST_NAME_NOT_THIS_MACHINE`, thân là chữ thường (không phải JSON). Request từ chính máy này không bị xét.

Lỗi có mã trả JSON `{code, message, args}` và header `X-I18n-Code`. Lỗi của việc (job, lượt tải) có thêm `NOT_ENOUGH_DISK_SPACE` khi ổ đĩa đầy.

## Công việc
| Endpoint | Việc |
|---|---|
| `POST /api/jobs` | dịch video (multipart: `file` hoặc `local_path`, cùng các tuỳ chọn) |
| `POST /api/jobs/url` | tải link rồi dịch (JSON) |
| `GET /api/jobs`, `GET /api/jobs/{id}` | danh sách, trạng thái (`queued`, `running`, `done`, `error`) |
| `DELETE /api/jobs/{id}[?cancel=true]` | chỉ trên máy (máy khác trả 403 `CAN_ONLY_CANCELLED_DELETED_FROM_MACHINE`): huỷ việc đang chờ/chạy (202), hoặc xoá việc đã kết thúc cùng thư mục của nó (204); file của việc đang được mở ở chỗ khác thì 409 `FILE_USE_TRY_AGAIN_LATER`, không xoá gì; `?cancel=true` chỉ huỷ: việc đã kết thúc trả 409 (không có mã), không xoá gì |
| `GET /api/jobs/{id}/files/{name}` | tải kết quả |
| `GET /api/jobs/{id}/source`, `POST /api/jobs/{id}/render` | xem video gốc, xuất từ phụ đề đã sửa; `render`: dòng kết thúc sau cuối video quá 1 giây, hay bắt đầu từ cuối video trở đi, trả 400 `INVALID_SUBTITLE_LINE_LIST_START_TIME`; mọi dòng trống trả 400 `NO_SUBTITLE_LINES_LEFT` |
| `POST /api/scripts` | đọc kịch bản; kịch bản chỉ gồm khoảng trắng hay ký tự điều khiển trả 400 `SCRIPT_IS_EMPTY` |
| `POST /api/comics`, `POST /api/comics/{id}/apply` | dịch ảnh, áp JSON đã sửa |
| `POST /api/voices`, `GET /api/voices`, `GET /api/voices/{name}/{file}` | train và lấy giọng; `{file}` là `reference.wav`, `metadata.csv` hoặc `profile.json` và chỉ lấy được trên máy (máy khác trả 403 `ONLY_AVAILABLE_MACHINE_RUNNING_APP_OPENED`); danh sách `GET /api/voices` vẫn mở cho máy khác trong mạng |
| `POST /api/prefetch` | tải sẵn model |
| `GET /api/config`, `GET /api/pick`, `GET /api/setup` | đường dẫn, hộp chọn file, trạng thái cài thư viện |

Tuỳ chọn thêm của job video: `clip` (`"0-30"`), `ocr_region` (`"x,y,w,h"` theo tỉ lệ khung), `vertical` (`blur`, `crop`), `song` (video chủ yếu là hát: bỏ bộ lọc giọng nói ngay từ lần nhận dạng đầu, chỉ với audio dài trên 15 giây).
Lồng tiếng: `tts` nhận thêm `vieneu` (VieNeu ONNX, phần `vieneu`), `vieneu-rust` (cùng giọng trên exe Rust, phần `vieneu-rust`, không cần Python), `clone` (VieNeu cho tiếng Việt khi đã tải, không thì XTTS) và `api` (giọng của nhà cung cấp AI đang chọn). Echo `tts`/`voice` theo từng người nói vẫn như cũ.
Kiểu phụ đề `.ass` (từ 2.1): `sub_font`, `sub_align` (`1..9`, neo bàn phím số; `sub_top` kiểu cũ vẫn nhận), `sub_margin_v` (0–35), `sub_bold`, `sub_italic`, `sub_outline` (0–6), `sub_outline_color`, `sub_shadow` (0–6), `sub_spacing` (0–10), `sub_effect` (`fade`, `pop`, `slide`, `glow`, `type`, `highlight` hoặc rỗng), `sub_highlight_color`; các trường cũ `sub_size`, `sub_color`, `sub_bg`, `sub_bg_opacity` giữ nguyên.

Ví dụ dịch từ link:
```json
{"url": "https://…", "tgt": "vi", "model": "small", "sub": true, "export_dir": "phim-1"}
```

| `POST /api/jobs/{id}/say` | đọc thử một câu bằng giọng của job (`{"text": "…"}` → wav); câu trống (chỉ khoảng trắng hay ký tự điều khiển) hoặc dài quá 2000 ký tự trả 400 `TEXT_READ_1_2000_CHARACTERS` |
| `POST /api/jobs/{id}/metadata` | AI viết tiêu đề, mô tả từ phụ đề (chỉ trên máy) |
| `GET|POST /api/logo` | ảnh logo (PNG/JPG, tối đa 5 MB; tải lên chỉ trên máy) |
| `GET|PUT /api/watch` | thư mục theo dõi (chỉ trên máy): `{"enabled": true, "folder": "…", "settings": {…}}` |
| `POST /api/product-videos` | video sản phẩm (multipart, ảnh và nhạc); ảnh trên 100 triệu điểm ảnh trả 400 `PICTURE_HAS_TOO_MANY_PIXELS` (args: tên ảnh, số triệu tối đa) |

Mọi việc dịch video xem nội dung file trước khi chạy, dù file đến từ đâu (tải lên, `local_path`, thư mục theo dõi, workflow): file không phải video hay âm thanh làm việc kết thúc với `errorCode` `UNSUPPORTED_FILE_TYPE`.

Job trả thêm `percent`, `stepSeconds`, `dub`, `review`, `clip`. Tuỳ chọn logo: `logo_pos` (`tl|tr|bl|br`), `logo_opacity` (0–1).

`PUT /api/config` (chỉ trên máy): `{"exportRoot": "D:\\Out", "importRoot": "D:\\In", "autoExport": true}`; chuỗi rỗng là về mặc định. Lưu vào `settings.user.json`.

## Soạn video, phân tích video (chỉ trên máy)
- `GET /api/compose/templates`: mẫu HTML dựng sẵn (mã, tên `{{…}}`, độ dài mặc định) cùng cỡ khung/fps/độ dài cho phép.
- `POST /api/compose/preview` `{template|html, data, resolution, at}` → một khung PNG tại giây `at`; `POST /api/compose/render` `{template|html, data, resolution, fps, seconds, audio, name}` → `{video, name, bytes, ms}` trong thư mục xuất `compose/`; `GET /api/compose/video/{name}` phát lại file MP4 đó. Edge headless chạy trên máy qua CDP, không ra mạng; HTML dài tối đa 2 triệu ký tự; `{{value}}` chỉ là chữ.
- `POST /api/analyze/breakdown` `{file, useAi}`: cắt cảnh bằng bộ lọc `scene` của ffmpeg (mốc và độ tin là số thật), mỗi cảnh một khung đại diện; `GET /api/analyze/frame/{index}` trả PNG của khung; kết quả lưu `.analyze-*` trong thư mục dữ liệu. File không phải video → 400 `ANALYZE_NOT_VIDEO`.

## Quay & chụp màn hình (`/api/capture`, chỉ trên máy)
Toàn bộ endpoint gắn `[LocalOnly]` (chặn mọi request từ mạng ngoài hoặc qua proxy/tunnel); tiến trình `capture.exe` gắn Windows Job Object nên tự dừng sạch khi đóng ứng dụng.
- `GET /api/capture/sources`: liệt kê màn hình (`monitors`), cửa sổ hiển thị đã lọc DWM cloaked (`windows`) và danh sách micro (`mics`).
- `GET /api/capture/thumbnail/{kind}/{id}[?maxWidth=320]`: trả ảnh PNG xem trước (`kind`: `monitor` hoặc `window`).
- `POST /api/capture/screenshot`: chụp 1 khung (`{target, region, cursor, border, format, name}`), lưu vào thư mục xuất (`ExportRoot`). Thiếu chỗ trống ổ đĩa trả 507 `NOT_ENOUGH_DISK_SPACE`.
- `POST /api/capture/start`: bắt đầu quay (`{target, region, fps, audio: {system, appPid, mic}, cursor, border, recordCursorLog, name}`). Đang có phiên quay trả 409; thiếu chỗ trống trả 507 `NOT_ENOUGH_DISK_SPACE`.
- `POST /api/capture/pause` · `POST /api/capture/resume` · `POST /api/capture/stop`: tạm dừng, tiếp tục hoặc dừng quay và hoàn tất file `.mp4` (từ `.mkv.part`).
- `GET /api/capture/status`: trạng thái hiện tại (`idle | recording | paused`, `elapsedMs`, `frames`, `bytes`, `encoder`, `out`, `cursorLog`).

## Font phụ đề (`/api/fonts`)
`GET /api/fonts[?refresh=1]` liệt kê font Windows và font tự nhập (cờ đủ dấu tiếng Việt, đề xuất); `POST /api/fonts` (multipart, chỉ trên máy: `.ttf/.otf/.ttc`, 25 MB/file, 100 file, chặn `.woff/.woff2`) → `{added, skipped}`; `DELETE /api/fonts/{file}` và `POST /api/fonts/open-folder` (chỉ trên máy); `GET /api/fonts/file/{file}` phục vụ file font cho `@font-face`.

## Shorts (`/api/shorts`, chỉ trên máy)
`GET /api/shorts/{id}?min=&max=&keywords=` (đề xuất đoạn), `GET /api/shorts/{id}/video?source=result|source`, `POST /api/shorts/{id}/make` (cắt clip, `sub_share_style` dùng chung kiểu phụ đề trang Video), `POST /api/shorts/{id}/rank` (AI chấm lại thứ tự đoạn), `POST /api/shorts/highlights` (AI chọn đoạn từ một job).

## Thư viện giọng (`/api/library`)
`GET catalog` · `GET sample/{key}` · `POST|GET download/{key}` · `GET|POST installed` · `PUT|DELETE installed/{name}` · `GET installed/{name}/sample`

## Mạng xã hội (`/api/social`, chỉ trên máy)
`GET accounts` · `POST youtube` (+ `GET youtube/callback`) · `POST facebook` · `POST threads` · `DELETE accounts/{platform}` · `GET machines` · `GET|POST posts` · `POST posts/{id}/retry[?sure=true[&seen=<tries>]]` · `POST posts/{id}/comment[?sure=true[&seen=<tries>]]` · `POST comment[?sure=true[&seen=<tries>]]` · `DELETE posts/{id}` · `GET|POST comment-defaults` · `GET videos` · `GET|POST affiliate` · `DELETE affiliate/{name}` · `POST affiliate/link`

`POST posts`: các trường tuỳ chọn `publishAt` (giờ đăng), `privacy` (`public|private|unlisted`, YouTube), `madeForKids`, `synthetic` (khai báo nội dung AI, YouTube), `platformScheduled` (chỉ YouTube: tải lên ngay và YouTube tự công bố đúng `publishAt`; bài vẫn ở trạng thái đang hẹn cho tới khi tải xong — bấm gửi lại không tạo bài trùng). `titles`, `descriptions`, `comments` là nội dung riêng cho từng nền tảng (`{"youtube": "…"}`); nền tảng không có tên trong đó dùng `title`, `description`, `comment` chung. Mọi nền tảng được kiểm với nội dung của nó trước khi lưu: một nền tảng bị từ chối (ví dụ 400 `POST_DESCRIPTION_TOO_LONG`, hoặc `POST_DESCRIPTION_TOO_LONG_BYTES` cho giới hạn tính bằng byte của YouTube; args: nền tảng, số tối đa, số đang có) thì không bài nào được thêm. Đã có một bài cùng nền tảng, cùng video (so cả khi đường dẫn viết khác) và cùng tiêu đề (bỏ qua khác biệt dấu cách và cách gõ dấu; chữ hoa thường vẫn tính là khác) đang hẹn, đang đăng, đã đăng hoặc không rõ kết quả, cách giờ đăng không quá 10 phút ("đăng ngay" tính là lúc này), thì trả 409 `POST_ALREADY_SCHEDULED` (args: tên nền tảng, tiêu đề, giờ của bài đó, mã bài đó) và không thêm gì. Chỉ gửi lại cùng nội dung kèm `"again": true` sau khi người dùng đồng ý thêm một bài nữa. `POST /api/calendar/posts/{id}/move` `{"publishAt", "again"}` theo cùng quy tắc khi dời bài lên giờ của một bài giống nó.

`POST posts/{id}/retry`: đăng lại bài lỗi hoặc lỡ giờ, hoặc gửi lại bình luận đầu tiên bị lỗi. Bài có kết quả không rõ (`errorCode` là `PUBLISH_RESULT_UNKNOWN_CHECK_PAGE` hoặc `APP_CLOSED_WHILE_POSTING_CHECK_PAGE`; bài lỗi, hoặc bài đã đăng mà bình luận lỗi) có thể đã lên mạng: không có `?sure=true` thì trả 409 kèm câu nhắc kiểm tra trang. Chỉ gửi `sure=true` sau khi người dùng đã kiểm tra và đồng ý. `seen` là trường `tries` của bài mà client đã hiện cho người dùng: bài đã được gửi lại kể từ đó (`tries` khác) thì trả 409 `POST_TRIED_AGAIN_SINCE_RELOAD`, client cần đọc lại danh sách. Không có `seen` thì chỉ xét `sure` như trước. Việc kiểm và xếp lại hàng là một bước có khoá: hai request đồng ý đến cùng lúc chỉ gửi một lần. Một `POST posts` nhiều nền tảng ghi mọi bài trong một lần ghi (lỗi thì không bài nào được lưu). Bài đã được gửi đi mà danh sách sau đó quay về bản cũ cũng thành bài không rõ kết quả. Không ghi được file trạng thái của máy này thì `retry` trả 503 `POST_STATE_NOT_WRITABLE`, bài chưa được xếp lại: thử lại sau.

`POST posts/{id}/comment` `{"comment": "…"}` (bài đã đăng) và `POST comment` `{"platform", "url", "comment"}` (thêm một bài đã có trên mạng theo link, rồi bình luận): bài có bình luận gần nhất không rõ kết quả cần `?sure=true` và `seen` như `retry` (thiếu thì 409 với câu nhắc kiểm tra trang; `seen` cũ thì 409 `POST_TRIED_AGAIN_SINCE_RELOAD`). Đang có một bình luận được gửi cho bài đó (kể cả bình luận đầu tiên tự gửi) thì 409 `COMMENT_ALREADY_BEING_SENT`.

`GET machines` trả `{"others": ["tên máy", …]}`: các máy khác đã chạy app trên cùng thư mục dữ liệu trong 10 phút gần đây. Client chỉ cảnh báo (`OTHER_MACHINE_SAME_DATA`), việc đăng vẫn chạy.

```json
{"platforms": ["facebook"], "localPath": "C:\\Videos\\a.mp4", "title": "…", "comment": "…", "publishAt": "2027-01-01T09:00:00+07:00"}
```

## Workflow (chỉ trên máy)
`POST /api/flows/{id}/run` cần thân JSON (`{}` là chạy thường) và trả `{id}`; workflow không có thì 404 `THIS_WORKFLOW_WAS_NOT_FOUND`, quá nhiều lượt đang chờ thì 429 `TOO_MANY_RUNS_WORKFLOW_WAITING`. Lượt chạy gần nhất kết thúc lỗi (bấm Dừng, app tắt hay bị buộc đóng, hoặc một khối lỗi) sau khi khối Đăng bài đã chạy hay đã xếp bài thì trả 409 `LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS`, không chạy gì: hỏi người dùng, họ xem Lịch đăng xong mà vẫn muốn chạy thì gửi lại `{"sure": true}`. Khối Đăng bài của lượt chạy không do người bấm (lịch, webhook, thư mục, kênh) gặp bài đã có trong lịch thì báo lỗi `POST_ALREADY_SCHEDULED` và không thêm (với Threads, bài cùng tiêu đề mà khác nội dung hay link video thì vẫn thêm); lượt chạy bằng `POST /api/flows/{id}/run` hay lệnh bot thì vẫn thêm. Webhook: `POST` hoặc `GET /api/hooks/{token}` (chỉ trên máy, thân JSON tối đa 100 KB) trả 202 `{id}`; mã sai hay workflow đang tắt trả 404; hàng đợi đầy trả 429. Mỗi lần gọi là một lượt chạy; từ 2.0.1, lệnh gọi có thể tự đặt tên bằng header `Idempotency-Key` (hoặc `?idempotency-key=`, tối đa 200 ký tự — dài hơn trả 400): cùng một khoá cho cùng một workflow trong 24 giờ trả 200 với `{id}` của lượt đầu và `"earlier": true`, không chạy lượt mới (một bên gọi thử lại sau khi mất câu trả lời không tạo bài đăng thứ hai). Không gửi khoá: mỗi lần gọi một lượt chạy như trước. Khoá được giữ ngoài thư mục dữ liệu (`hook-keys.json` trong LocalState, 1000 khoá mới nhất mỗi workflow). Trigger thư mục: file trùng nội dung một file đã chạy (SHA-256) không chạy lại (`WORKFLOW_FILE_SAME_BYTES_NOT_RUN_AGAIN` trong Lịch sử chạy khi tên khác); file có tên giống kết quả (`.<đích>.`) không chạy (`WORKFLOW_FILE_NAMED_LIKE_RESULT_SKIPPED`, báo một lần).

Lịch sử chạy (`flow-runs.json`): đang bị chương trình khác giữ thì `POST /api/flows/{id}/run`, `GET /api/flows/runs`, `POST /api/flows/runs/{id}/stop` và `/api/hooks/{token}` trả 503 `FILE_USE_TRY_AGAIN_LATER`, không chạy gì: gọi lại sau. File hỏng được giữ thành `flow-runs.json.bad`; mỗi workflow có khối Đăng bài nhận một lượt lỗi `RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING` (args: tên file giữ lại) trong `GET /api/flows/runs`, và `POST /api/flows/{id}/run` cho workflow đó trả 409 `LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS` cho tới khi gửi `{"sure": true}`.

Khối Gọi HTTP: không đi theo chuyển hướng; câu trả lời 3xx là kết quả của khối (`status`, `body`, và `location` là header `Location`), các mã ngoài 2xx và 3xx vẫn là lỗi `SERVER_RETURNED_2`. Giá trị `{{…}}` làm giao thức, tên máy chủ hay cổng của địa chỉ khác với phần đã viết thì khối lỗi `VALUE_ADDRESS_CHANGED_SERVER_NOTHING_SENT`, không gửi gì. Trong tên máy chủ, `{{…}}` chỉ được là trọn các tên đứng trước một tên miền đã viết (`{{shop}}.example.com`; chữ, số, `-`, `_`, `.`); ở giữa một tên, ở cuối tên máy chủ, ở cổng hay ở phần `user:mật khẩu@` thì khối lỗi với mã này. Địa chỉ bắt đầu bằng `{{…}}` (không có giao thức viết sẵn) hoặc có tên máy chủ gồm toàn `{{…}}` thì không bị xét.

## Sửa ở nhiều cửa sổ (`seen`, chỉ trên máy)
Một số mục trả kèm dấu `seen` của bản đang lưu. Gửi lại dấu đó khi lưu: mục đã được lưu ở nơi khác kể từ lúc đọc thì trả 409 `RECORD_CHANGED_ELSEWHERE` và không lưu gì; đọc lại rồi sửa lại. Không gửi `seen` thì lưu như trước.

| Mục | Đọc dấu ở | Gửi khi lưu |
|---|---|---|
| Sản phẩm | `GET /api/products`: `seen` của từng sản phẩm | `POST /api/products`, `seen` trong sản phẩm |
| Agent | `GET /api/agent` (`agents[i].seen`) hoặc `GET /api/agent/agents/{id}` | `POST /api/agent/agents`, `seen` trong agent |
| Giới hạn agent | `GET /api/agent`: `limits.seen` | `PUT /api/agent/limits`, `seen` trong thân |
| Bot | `GET /api/bots/list`: `bots[i].seen` | `PUT /api/bots/{id}` `{"bot", "token", "key", "seen"}` |
| Khoản thu chi | `GET /api/ledger`: `seen` của từng khoản | `POST /api/ledger`, `seen` trong khoản |
| Cổng cho người dùng từ xa | `GET /api/portal`: `seen` | `PUT /api/portal` `{"settings", "certPassword", "seen"}` |

Sản phẩm, agent, bot hay khoản thu chi đã bị xoá ở nơi khác thì lần lưu kèm mã của nó trả 404 (`PRODUCTS_NOT_FOUND`, `NO_SUCH_AGENT`, `NO_SUCH_BOT`, `LEDGER_ENTRY_NOT_FOUND`), không tạo lại; muốn tạo lại thì gọi tạo mới không có mã.

## Cài đặt (`/api/prefs`, chỉ trên máy)
- `GET /api/prefs` trả `{values, keys, notice}`; key chỉ là `********`. `notice` (thường là null) là `{text, code, args}` khi file cài đặt bị hỏng và đã được giữ lại thành `.bad`: `PREFS_DAMAGED_RECOVERED` (tên file giữ lại, số cài đặt, số key lấy lại được) hoặc `PREFS_DAMAGED_NOTHING_RECOVERED`. Hiện cho người dùng một lần rồi gọi `DELETE /api/prefs/notice` (204).
- `PUT /api/prefs` `{values, keys}` gộp vào bản đang lưu. File bị chương trình khác giữ thì 500 và không ghi gì (`GET` cũng trả 500, không trả bản rỗng). Lần ghi gặp file hỏng trả 500 `FILE_DAMAGED_NOT_SAVED_OLD_KEPT_AS_BAD` một lần; gửi lại thì được lưu. Quá số key cho phép thì 400 `AT_MOST_KEYS`, phần còn lại vẫn được lưu.

## Thu thập dữ liệu (`/api/crawl`, chỉ trên máy)
```json
{"urls": ["https://…"], "follow": false, "maxPages": 20,
 "ai": {"provider": "openai", "url": "http://localhost:11434/v1", "model": "…", "instruction": "…"}}
```
Trả `{id}`; theo dõi bằng `/api/jobs/{id}`, kết quả `data.csv`, `data.json`.

## Nhập từ nơi khác (chỉ trên máy)
- `POST /api/modules/unpack` `{"path": "…zip", "agree": false, "trust": false}`: cài các phần còn thiếu từ gói ngoại tuyến. Gói không do bản cài này tạo cần `"trust": true` (người dùng đã đồng ý); thiếu thì 409 `PACK_NOT_MADE_HERE`, chưa cài gì. `agree` là đồng ý giấy phép.
- `POST /api/backup/inspect` `{"path": "…"}`: với `.zip`, mỗi mục trong `items` có thêm `programs`: số file model dạng `.pt`, `.pth`, `.th`, `.bin` (nạp vào có thể chạy mã).
- `POST /api/backup/import` `{"path", "sections", "password", "restoreRights", "items", "programs": false}`: các file trên mà cần chép thì phải có `"programs": true`; thiếu thì 400 `BACKUP_HAS_PROGRAM_FILES`, chưa nhập gì. ID Admin của bot không bao giờ lấy từ file, kể cả với `restoreRights`.
- `POST /api/excel/{list}` (`list`: `ledger`, `products`, `posts`, `channels`; form `file`): trả `{added, skipped, refused, notice}`. `notice` (có thể null) là `{code, text, args}`: `EXCEL_POSTS_SCHEDULED` (số bài, nền tảng, giờ sớm nhất, các dòng) hoặc `EXCEL_CHANNELS_IMPORTED_OFF`. Với `posts`, video phải là mã job hoặc file trong thư mục nhập, xuất hay dữ liệu của app (dòng khác bị từ chối với `EXCEL_POST_VIDEO_NOT_IN_APP_FOLDERS`); với `channels`, kênh luôn vào ở trạng thái tắt. Với `posts`, dòng cách một bài giống nó (cùng nền tảng, video, tiêu đề) không quá 10 phút bị từ chối với `POST_ALREADY_SCHEDULED` (cả khi `?check=1`); dòng cùng nền tảng, tiêu đề và phút đăng thì tính là `skipped`. `POST /api/excel/{list}/rows` trả cùng dạng (`?check=1`: chạy thử, trả `problems` thay cho `refused`). File có dòng ẩn hay dòng thấp gần bằng không mà có dữ liệu trả 400 `EXCEL_HIDDEN_ROWS`; cột được nhập mà ẩn, hẹp gần bằng không hay có định dạng `;;;` trả 400 `EXCEL_HIDDEN_COLUMNS` (cột ẩn không được nhập thì không sao).

## Dòng lệnh Python
`python -m arikobot.cli <nguồn> [tuỳ chọn]`; xem đầy đủ bằng `--help`. Thường dùng:

| Việc | Tham số |
|---|---|
| Dịch video | `--tgt vi --sub --dub --ocr` |
| Chỉ một đoạn | `--clip 1:00-1:30` |
| Vùng chữ, khung dọc | `--ocr --ocr-region 0,0.667,1,0.333`, `--vertical blur` hoặc `crop` |
| Ảnh | `--comic --src ja --tgt vi` |
| Kịch bản | `--script --roles "An=piper:<giọng>,Binh=sapi"` |
| Video hát | `--song` (bỏ lọc giọng nói ngay lần đầu) |
| Giọng VieNeu Rust | `--tts vieneu-rust` (phần `vieneu-rust`, không cần Python) |
| Train giọng | `--voice-train <tên> --ranges 00:10-01:30` |
| Xem lại rồi xuất | `--review`, sau đó `--segments file.json` |
| Tải sẵn model | `--prefetch --src en --tgt vi` |

## Cấu hình ASP.NET
Đặt trong `settings.user.json` cạnh exe, biến môi trường, hoặc tham số `--VideoTranslator:Tên=giá trị`.

| Khoá | Ý nghĩa |
|---|---|
| `VideoTranslator:Root`, `:Python` | thư mục repo, đường dẫn Python |
| `:DataDir`, `:ExportRoot`, `:ImportRoot` | thư mục dữ liệu, xuất, nhập |
| `:MaxJobs` | số việc chạy cùng lúc (mặc định 1) |
| `:NoBrowser` | không tự mở trình duyệt |
| `:AllowedHosts` | tên thêm mà máy khác trong mạng được dùng để gọi app (cách nhau bằng `,` `;` hoặc dấu cách); tên của chính máy này luôn được nhận |
| `:LocalStateDir` | thư mục giữ những dấu phải còn khi thư mục dữ liệu quay về bản cũ (bài đã gửi đi, lượt Telegram đã đọc); mặc định một thư mục riêng của người dùng Windows, đặt theo thư mục dữ liệu, không nằm trong thư mục dữ liệu |
| `urls` | địa chỉ lắng nghe (bản đóng gói mặc định `http://127.0.0.1:5000`). Không đưa cổng này ra internet qua tunnel hay mở cổng trên router: request đi qua một tunnel chạy trên máy này đến từ `127.0.0.1`, và nếu tunnel đặt `Host` là `127.0.0.1` thì nó qua được mọi endpoint "chỉ trên máy". Chỉ đưa cổng của trang cho người dùng từ xa ra ngoài |

Mỗi thư mục dữ liệu chỉ có một máy chủ: máy chủ đang chạy giữ file `server.lock` trong thư mục đó (ghi địa chỉ của nó). Máy chủ thứ hai trên cùng `DataDir`, ở bất kỳ địa chỉ nào, in `AGENT_WORKFLOW_ALREADY_RUNNING_SAME_DATA: …` ra stderr và thoát với mã 3 trước khi chạy dịch vụ nào. Cửa sổ desktop gặp mã này thì hiện máy chủ đang chạy.
