# Kiến trúc

```
Trình duyệt (React) ──HTTP──> ASP.NET Core (ArikoBot.Web)
                                 ├─ chạy tiến trình: python -m arikobot.cli …   (nhận dạng, dịch, giọng, OCR)
                                 ├─ đăng mạng xã hội + lịch (C#)
                                 └─ thu thập dữ liệu web (C#)
```

Server là ASP.NET; server FastAPI tối giản `api.py` đã bị xoá ở 2.0 (cùng `fastapi`, `uvicorn`, `python-multipart` khỏi requirements).

**Dịch offline** (`translate_direct.py`): đọc thẳng các gói ngôn ngữ Argos bằng CTranslate2 + SentencePiece; không dùng thư viện `argostranslate`, stanza hay torch. Gói nằm ở thư mục của argostranslate (`ARGOS_PACKAGES_DIR`, hoặc `~/.local/share/argos-translate/packages`), tải từ chỉ mục Argos khi thiếu. Đường cũ chỉ chạy khi đặt biến `VT_MT=argos` **và** `argostranslate` đã cài (`cli.py:make_translator`); runtime của bộ cài không có nó, nên rơi về đường mới.

**Bản cài không có torch.** `tools/make-installer.ps1` gỡ torch và các phần tải thêm khỏi runtime rồi kiểm `torch` không nằm trong đó; phần nào cần (`ocr`, `manga`, `separate`, `lama`, `xtts`) kéo `torch` về khi tải.

**Engine lồng tiếng** (`tts.py:make_engine`): `sapi` (giọng Windows, gọi COM bằng `comtypes`), `piper`, `xtts`, `vieneu`, `clone`. `clone` (và "chưa chọn engine" với giọng đã train) chọn VieNeu khi ngôn ngữ đích là `vi` và `vieneu` đã cài, còn lại XTTS. VieNeu (Apache-2.0, ONNX, không cần torch) là phần tải thêm; chưa ai nghe kỹ chất lượng.

**Chữ vẽ lên ảnh** (`core.py:text_engine`): Arabic, Ba Tư, Do Thái, Hindi, Thái dùng RAQM của Pillow khi có `libfribidi-0.dll` (`third_party/fribidi/`, LGPL-2.1+, chép cạnh `python.exe` lúc build bộ cài); không có thì dùng cách vẽ cơ bản.

## Thư mục
| Đường dẫn | Nội dung |
|---|---|
| `arikobot/` | pipeline Python: `cli.py` (điều phối), `translate_direct.py` (dịch offline), `parts.py` (báo thiếu phần tải thêm), `speakers.py`, `tts.py`, `script.py`, `comic.py`, `voicetrain.py`, `refine.py`, `ocr.py` (chọn engine đọc chữ), `ai_engines.py` (AI ngoài cho từng bước) |
| `ArikoBot.Web/` | `Controllers/`, `JobRunner.cs` (hàng đợi, lịch sử), `Social.cs`, `Crawler.cs`, `Downloader.cs`, `Setup.cs`, `Modules.cs` (chín phần tải thêm: `gpu`, `lama`, `xtts`, `ocr`, `manga`, `separate`, `vieneu`, `torch`, `youtube`; `torch` là thư viện dùng chung, được tải cùng phần đầu tiên cần nó (`Requires`); Deno của `youtube` nằm ở `data/tools/deno.exe`), `LocalPath.cs` (`Settled`: file đã chép xong, dùng chung cho thư mục theo dõi và workflow), `SafeFile.cs` (ghi an toàn, file hỏng giữ thành `.bad`), `SameOrigin.cs` (chặn trang khác site, kể cả cổng khác của localhost, gọi `/api/`) |
| `ui-native/` | cửa sổ Rust (GPUI): `pages/` mỗi trang một module, `need.rs` (cổng tải phần thiếu), `pages/bot_editor.rs` (trình sửa bot), `menu.rs`, `theme.rs` |
| `rust/vtcore/` | phần dùng chung viết bằng Rust, máy chủ gọi trực tiếp: hiện có lớp gọi AI ngoài (danh sách nhà cung cấp, gọi API, đếm token). `dotnet build` tự build bằng cargo |
| `rust/voice/` | chương trình `voice.exe` đổi giọng (lấy từ dự án VoiceMod): `serve` nhận lệnh JSON từng dòng cho phần trực tiếp, `convert` đổi giọng một file. `ArikoBot.Web/Changer.cs` chạy và điều khiển nó |
| `ArikoBot.Setup/` | chương trình cài đặt |
| `ArikoBot.WebSetup/` | exe nhỏ tải bản phát hành rồi chạy bộ cài (đặt ở nhánh `installer`) |
| `frontend/` | mã nguồn giao diện React |
| `arikobot/web/`, `ArikoBot.Web/wwwroot/` | giao diện đã build (không sửa tay) |
| `tools/`, `tests/` | script build và test |

## Giao diện React (`frontend/src`)
| Phần | Vai trò |
|---|---|
| `App.jsx`, `shell/` | khởi động và khung giao diện (`Shell.jsx`: dải cha, cột trang con, thanh trên; `JobPill.jsx`: viên việc; `CommandPalette.jsx`: Ctrl K); trang đang bật luôn được giữ (chỉ ẩn) để không mất dữ liệu đang nhập, chức năng đã tắt thì không dựng; tab hiện tại nằm ở `#hash` |
| `context.jsx` | cài đặt, trạng thái cài thư viện, giọng đã cài, skill, kiểu phụ đề, bản nháp bài đăng; `JobsCtx`: một lần hỏi danh sách việc cho viên việc và các trang Trang chủ |
| `components/ui.jsx` | ô nhập, chọn, đường dẫn, chọn skill |
| `components/job.jsx` | gửi job, theo dõi, kết quả, xem và sửa phụ đề |
| `modules/` | mỗi cha một thư mục, sáu cha theo thứ tự trên dải: `home` (Tổng quan, Công việc), `translate`, `voice` (thư viện giọng, tạo giọng, `script/`, `changer/`), `auto` (workflow, thư mục theo dõi, theo dõi kênh, `agent/`, Skill hai tab), `share`, `system` (`appearance/`, `translation/`, `features/`, `machine/`); mỗi thư mục có các trang, phần con của trang và `index.js` liệt kê chức năng (cha có `children` chia nhóm, `{ section }` là nhãn nhóm). Trang có thể khai báo `needs` (phần tải thêm) và được bọc bởi `components/NeedGate.jsx`; trang có nhiều phần chia tab ngay trong trang bằng một thanh tab dùng chung (Thư viện giọng, Âm thanh, Agent, Skill). Cửa sổ Rust làm cùng việc: cổng tải ở `need.rs`, Ctrl K tìm trang |
| `lib/` | `api.js`, `langs.js`, `skills.js`, `workflow.js` (logic đồ thị, không phụ thuộc giao diện) |
| `lang/`, `modules/<module>/lang/` | chữ của giao diện theo mã (`START_CHANGING_VOICE`): `vi.json`, `en.json`, `zh.json`; câu chỉ một module dùng nằm trong module đó, còn lại ở `lang/` chung. Trang gọi `tx('MÃ', giá trị…)`, không viết chữ tiếng Việt trong mã nguồn. Thêm câu: ghi mã vào ba file (file nào cũng được) rồi chạy `node tools/i18n_keys.mjs --sort`. Máy chủ, Python, Rust vẫn gửi câu tiếng Việt: mỗi câu phải trùng bản `vi` của một mã |

**Workflow chạy trên máy chủ** (`ArikoBot.Web/Flows.cs`): danh sách workflow nằm trong khoá `vt-workflow` (nên backup đã bao gồm), lịch sử ở `data/flow-runs.json`, trạng thái trigger ở `data/flow-state.json`. Chuỗi node video được `lib/workflow.js` đổi sẵn thành thiết lập job khi lưu (`job`), server chỉ chạy job đó. Thêm một loại node: một mục trong bảng `T` của `workflow.js` và một nhánh trong `FlowEngine.One`.

Thêm một chức năng: tạo `modules/<cha>/XPage.jsx`, thêm một dòng vào `index.js` của cha đó (cha mới: thêm thư mục và một dòng trong `modules/index.js`), chạy `npm run build`. Khi phát triển: `npm run dev` (proxy `/api` tới cổng 5000).

`localStorage`: `vt-settings`, `vt-video`, `vt-style`, `vt-presets`, `vt-draft-<job>`, `vt-workflow`, `vt-skills`, `vt-post-disclosure`, `vt-post-links`.

## Thêm ở 2.0 (máy chủ)
Mã chưa commit và chưa chạy với dịch vụ thật. Trừ khi ghi khác, controller có `[LocalOnly]` (chỉ loopback và tên máy `127.0.0.1`/`localhost`/`[::1]`).

| File | Vai trò, endpoint | Dữ liệu |
|---|---|---|
| `Downloads.cs`, `Controllers/DownloadsController.cs` | Tải video: tách link từ đoạn chia sẻ, gỡ link affiliate bọc ngoài; `POST /api/downloads/links`, `POST /api/downloads/probe`, `POST /api/downloads` (mỗi link một job), `GET /api/downloads`, `GET/PUT /api/downloads/cookies`; huỷ/xoá qua `DELETE /api/jobs/{id}` | `data/<job>/out/<tiêu đề>.<đuôi>`, `data/<job>/download.json`; đường dẫn cookies.txt ở khoá prefs `vt-dl-cookies` |
| `Downloader.cs` | yt-dlp (`python -m yt_dlp --ignore-config`, không `--cookies-from-browser`), HTTP trực tiếp, giới hạn `VideoTranslator:Download:MaxMb`, chỉ giao thức http(s)/HLS/DASH | thư mục tạm `vt-probe-*` |
| `GuardProxy.cs` | proxy HTTP/CONNECT trên `127.0.0.1` cho từng lần chạy yt-dlp, mật khẩu ngẫu nhiên; mọi kết nối ra qua `Crawler.ConnectPublicAsync` (phân giải một lần, chỉ IP công khai) nên chặn cả chuyển hướng và DNS rebinding sang địa chỉ nội bộ | không lưu, không ghi log |
| `Shorts.cs`, `Controllers/ShortsController.cs` | Cắt clip ngắn: `GET /api/shorts/{id}` (đề xuất), `GET /api/shorts/{id}/video`, `POST /api/shorts/{id}/make`, `POST /api/shorts/{id}/rank` (AI xếp hạng, tuỳ chọn) | job mới `data/<job>/out/<tên>.clip-NN.mp4` + `.srt` |
| `Controllers/ThumbnailsController.cs` | Ảnh bìa (vẽ ở trình duyệt, `frontend/src/lib/thumbnail.js`): `GET/POST /api/jobs/{id}/thumbnail` | `data/<job>/out/thumbnail.png|jpg`, `Files.thumbnail` trong `job.json` |
| `PostText.cs`, `frontend/src/lib/postText.js` | giới hạn từng nền tảng, gợi ý nội dung không AI, hashtag, dòng công bố (thêm ở trình duyệt); `GET /api/post/limits`, `POST /api/jobs/{id}/metadata` | `localStorage` `vt-post-disclosure`, `vt-post-links` |
| `Controllers/CalendarController.cs`, `frontend/src/lib/calendar.js` | Lịch nội dung: `GET /api/calendar/posts?from&to`, `POST /api/calendar/posts/{id}/move` | `data/social/posts.json` |
| `SocialStats.cs`, `Controllers/StatsController.cs` | Số liệu bài đăng (dịch vụ nền): `GET /api/social/stats`, `POST /api/social/stats/refresh`, `POST /api/social/stats/settings` | `data/social/stats.json` |
| `SocialSessions.cs` | giữ đăng nhập (dịch vụ nền): làm mới token YouTube/Threads, kiểm token Trang Meta; `POST /api/social/accounts/{platform}/refresh`, trạng thái trong `GET /api/social/accounts` | thêm trường vào `data/social/accounts.json` (mã hoá) |
| `Products.cs`, `Controllers/ProductsController.cs` | Sổ sản phẩm: `GET/POST /api/products`, `DELETE /api/products/{id}`, `POST /api/products/link`, `GET /api/products/links`, `PUT/DELETE /api/products/links/{id}`, `POST /api/products/report/preview`, `POST /api/products/report/import`, `GET /api/products/report`, `GET /api/products/report/networks`, `DELETE /api/products/report/{network}` | `store.db`: `products`, `links`, `report`, `reportmap` |
| `ProductVideos.cs`, `Controllers/ProductVideosController.cs` | Video sản phẩm (ffmpeg + libass, giọng qua `cli --script`): `POST /api/product-videos`, `POST /api/product-videos/page` (đọc ảnh trang sản phẩm, chặn địa chỉ nội bộ) | `data/<job>/out/video-san-pham.mp4` |
| `Ledger.cs`, `Controllers/LedgerController.cs`, `frontend/src/lib/{ledger,bio}.js` | Sổ thu chi: `GET/POST /api/ledger`, `DELETE /api/ledger/{id}`, `POST /api/ledger/import`. Trang link (HTML dựng ở trình duyệt): `GET/PUT /api/bio`, `POST /api/bio/save` | `store.db`: `ledger`, `bio` (khoá `main`); file `<ExportRoot>/bio/index.html` |
| `Flows.cs` (node `reframe`), `frontend/src/lib/workflow.js` (`TEMPLATES`) | node Đổi khung, mẫu "Dịch + phụ đề", "Từ link đến bài đăng" | `<ExportRoot>/reframe/` |
| `Prefs.cs` (`vt-accounts`), `frontend/src/lib/accounts.js` | Tài khoản AI: danh sách không key ở `vt-accounts`, key mã hoá ở ô `acct:<id>`, tài khoản đang dùng là `vt-settings.racct` và được chép vào ô `provider|url` mà mọi nơi gọi AI đọc; không xoay vòng tài khoản; `POST /api/prefs/test` | `data/prefs.json` |
| `AgentActions.cs` (gọi từ `Agent.cs`, `AgentController.cs`) | thao tác agent đề xuất, chạy khi người dùng bấm: `GET /api/agent/agents/{id}/actions`, `POST /api/agent/agents/{id}/actions/{pid}` | bảng `proposal` trong `data/agent.db` |
| `Modules.cs`, `Controllers/ModulesController.cs` | phần tải thêm v2 (cài đè → kiểm → dọn, `Requires`): `POST /api/modules/cleanup`, `POST /api/modules/cleanup/open` | `data/module-<id>.json` (gói, model đã thêm), `data/cleanup.json` (cần xoá tay), model ở `<Root>/models/…` |
| `OfflinePacks.cs` | gói ngoại tuyến (zip theo định dạng backup, nhóm `part`, kèm wheel và model): `POST /api/modules/pack`, `POST /api/modules/unpack` | `<ExportRoot>/videotranslator-pack-<id>-<thời gian>.zip` |
| `Migrate.cs` | chạy một lần lúc khởi động khi `Schema` trong prefs < 2: sao lưu dữ liệu 1.x (không key) rồi thêm bảng `meta(version=2)` vào `store.db`, `agent.db` | `data/backup-1.x-<ngày>.zip` |
| `Estimate.cs`, `Controllers/EstimateController.cs` | ước lượng thời gian = trung vị giây/phút video của từng bước từ các job xong cùng thiết lập (cần ≥ 2); `GET /api/estimate` | đọc `data/*/job.json` |
| `Xlsx.cs`, `Controllers/ExcelController.cs`, `frontend/src/components/ExcelBar.jsx`, `ui-native/src/pages/excel.rs` | Excel cho `ledger`, `products`, `posts`, `channels`. `Xlsx.cs` đọc/ghi `.xlsx` không thư viện ngoài (một trang tính, chữ và số; ô ngày đọc thành ISO; ≤ 10 MB, ≤ 5000 dòng, chặn zip bomb, DTD, file macro, file mã hoá/`.xls`). `GET /api/excel/{list}` (xuất), `GET /api/excel/{list}/template` (hai dòng mẫu, bị từ chối khi chưa sửa), `POST /api/excel/{list}` (nhập: `{added, skipped, refused:[{row, code, text, args}]}`, `row` = số dòng Excel). Mọi dòng qua một hàm `Apply` với cùng kiểm tra của trang (`Ledger.Clean`, `Products.Clean`, `SocialController.Add`, `ChannelsController.Add`); bài đăng luôn cần giờ tương lai. Các endpoint `…/rows`, `…/read`, `…/file` phục vụ bảng sửa trong app (`ExcelSheet.jsx`), chưa mở từ giao diện ở 2.0.0 | ghi vào kho của từng danh sách |
| `Channels.cs`, `Controllers/ChannelsController.cs`, `frontend/src/modules/auto/ChannelsPage.jsx` | Theo dõi kênh (dịch vụ nền, yt-dlp qua `Downloader.ListAsync`): lần đầu chỉ ghi nhận, sau đó liệt kê video mới và làm việc đã chọn với tối đa 3 video mỗi lần; một link chỉ một kênh; `GET/POST /api/channels`, `PUT/DELETE /api/channels/{id}`, `POST /api/channels/{id}/check`, `POST /api/channels/videos/{id}/download` | `data/channels.json` |

**Python**: `arikobot/ocr.py` chọn engine đọc chữ theo ngôn ngữ nguồn (`auto`: RapidOCR, trừ `vi hi th ar` dùng EasyOCR; `he` báo không đọc được; RapidOCR lỗi thì rơi về EasyOCR nếu ngôn ngữ đó có model). Gói nhận dạng theo hệ chữ tải vào `<Root>/models/rapidocr` (đổi bằng `VT_OCR_MODELS`), kiểm SHA-256. `arikobot/ai_engines.py`: engine AI ngoài cho từng bước (`--translate-engine ai`, `--ocr-engine ai` gửi ảnh cắt, `--asr-engine api` gửi âm thanh mp3, `--tts api` gửi chữ), không rơi về engine trên máy; key qua `REFINE_API_KEY`.

**Engine AI ngoài theo bước**: trang Video, Dịch ảnh và Workflow gửi `translate_engine`, `asr_engine`, `ocr_engine`, `tts=api`; `JobsController` từ chối khi chưa có nhà cung cấp, `JobRunner` thêm cờ dòng lệnh và đặt key vào biến môi trường `REFINE_API_KEY` (không bao giờ trên dòng lệnh). `ai_engines.py` xoá key khỏi mọi câu lỗi. Âm thanh chỉ với `openai`, `groq` (hoặc máy chủ tương thích OpenAI); model mặc định: STT `whisper-1` / `whisper-large-v3-turbo`, TTS `tts-1` / `canopylabs/orpheus-v1-english` (chỉ tiếng Anh, tối đa 200 ký tự mỗi lần gọi nên câu dài được tách). Dịch theo lô 25 dòng có đánh số; câu trả lời thiếu số, thừa số hay trùng số bị coi là sai, hỏi lại rồi chia đôi, cuối cùng báo `AI_LINE_MISSING`.

**Giữ đăng nhập** (`SocialSessions.cs`): mọi chỗ lấy token mạng xã hội đi qua một hàm `Token`; mỗi tài khoản chỉ có một lần làm mới đang chạy (người gọi thứ hai chờ chính lần đó, vì token xoay vòng làm mới hai lần sẽ đăng xuất). Dịch vụ nền xem khoảng 10 phút một lần (`VideoTranslator:Social:KeepSeconds`), làm mới khi token còn nửa thời hạn, kiểm Google/Meta mỗi ngày, không làm mới token Threads dưới 24 giờ tuổi. Lỗi mạng thì giữ token cũ, thử lại giãn dần (tối đa 6 giờ); chỉ khi nền tảng nói grant không hợp lệ mới đánh dấu cần kết nối lại. Câu lỗi và log giữ tên tham số, không giữ giá trị token. `Risk()` cho `sessionRisk` của bài đã hẹn (`reconnect` | `expires`).

**Thao tác của agent** (`AgentActions.cs`): danh mục cố định (`Catalogue`); model chỉ đề xuất, máy chủ kiểm tham số theo danh mục và quyền của agent rồi lưu vào bảng `proposal`. Đề xuất sống 10 phút (`Lifetime`), mỗi agent tối đa 5 đề xuất trong 10 phút, mỗi câu trả lời một đề xuất. Khi người dùng bấm, `Agent.Decide` đổi trạng thái `pending` → `running` bằng một câu `UPDATE` có điều kiện nên mỗi đề xuất chỉ chạy một lần; tham số được kiểm lại rồi chạy qua controller của trang (cùng kiểm tra). Workflow có khối `social`, `notify`, `http`, `write` không được đề xuất.

**Tài khoản AI có tên** (`Prefs.cs`): khoá prefs `vt-accounts` giữ danh sách (tên, nhà cung cấp, model, địa chỉ), không có key. Key của mỗi tài khoản nằm trong ô `acct:<id>` (mã hoá). Tài khoản đang dùng (`vt-settings.racct`) cho mượn đúng chuỗi đã mã hoá sang ô `provider|url`, nên đổi tài khoản không phải gõ lại key và không giải mã lại. Key gõ khi chưa dùng tài khoản nào (chỉ nằm ở ô `provider|url`) không mất khi chuyển sang một tài khoản cùng nhà cung cấp và địa chỉ: tài khoản đó nhận key nếu chưa có, còn không thì key được giữ thành một tài khoản mới. Lần đầu mở 2.0, `FirstAccount` biến nhà cung cấp cũ thành tài khoản đầu tiên.

**Khoá cài đặt** (`Modules.cs`, `Installing`): một `SemaphoreSlim(1,1)` cho mọi lần cài, gỡ, cài từ gói ngoại tuyến, vì tất cả ghi chung một `site-packages`. Việc đến sau hiện bước `WAITING`; khi tới lượt, nếu phần đó đã được việc trước mang về thì kết thúc ngay.

**Sao lưu** (`Controllers/BackupController.cs`, `BackupFiles.cs`): có các mục `products`, `ledger`, `bio`, `stats`. Mã webhook (`t_webhook.token`) và header khối `http` (`FlowSecret`) luôn bị lấy khỏi phần `vt-workflow` thường; chúng chỉ nằm trong phần niêm phong bằng mật khẩu (`Secrets.FlowSecrets`, khoá `"flow id/node id/field"`). Khi nhập, ô trống được điền lần lượt từ phần niêm phong (nếu có mật khẩu), rồi từ giá trị máy đang có ở cùng khối, còn không thì để trống; workflow nhập vào luôn tắt. File cũ có sẵn giá trị trong phần thường thì giữ nguyên.

## Luồng một job video
1. `JobsController` kiểm tra tham số, lưu file vào `data/<id>/`.
2. `JobRunner` xếp hàng (`MaxJobs`, mặc định 1), chạy CLI Python, lấy dòng in ra làm trạng thái.
3. Kết quả ở `data/<id>/out/`, chép ra thư mục xuất nếu có; `job.json` giữ lịch sử.

## An toàn
- Đường dẫn cục bộ: chỉ từ chính máy, đường dẫn tuyệt đối, không UNC, không `..`.
- `api/social`, `api/crawl`: chỉ loopback **và** tên máy `127.0.0.1`/`localhost` (chống DNS rebinding).
- Crawler chặn địa chỉ nội bộ lúc kết nối; CSV vô hiệu hoá công thức.
- Token mạng xã hội mã hoá trên đĩa; API key AI truyền cho Python qua biến môi trường.
- App không có đăng nhập: đừng mở ra mạng ngoài.

## Test
| Lệnh | Kiểm tra |
|---|---|
| `python -m unittest discover tests` | hàm lõi Python |
| `node tests/segments_test.mjs` | tách/gộp dòng, đổi mốc thời gian |
| `node tests/features_e2e.js` | logo, AI viết bài, bản nháp, đọc thử, thư mục theo dõi |
| `node tests/social_e2e.js` | đăng bài, lịch, affiliate, crawl với máy chủ giả |
| `node tests/ui_smoke.js [--video]` | bấm thử giao diện thật |
