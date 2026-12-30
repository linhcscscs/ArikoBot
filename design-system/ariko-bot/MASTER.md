# Ariko Bot — MASTER Design System (UI v2)

> **Nguồn chân lý thị giác duy nhất** cho React (`frontend/src/**`) và cửa sổ Rust GPUI (`ui-native/src/**`).
> Bản tham chiếu trực quan đã chốt: [`docs/design/ui-mockup-v2.html`](../../docs/design/ui-mockup-v2.html) (29/12/2026).
> Giá trị số nằm trong [`tokens.json`](tokens.json) (DTCG 3 lớp). Đặc tả chi tiết: [`docs/specs/ui-v2/`](../../docs/specs/ui-v2/README.md).
> Tài liệu này không chứa dữ liệu bí mật; mọi thứ ở đây là quy chuẩn công khai của giao diện.

---

## 1. Hai núm chỉnh: Density & Motion

| Núm | Giá trị | Hệ quả |
|---|---|---|
| **Density** | `8/10` | Chặt gọn kiểu công cụ studio: chữ thân `13.5px/1.5`, nút `13px`, bảng `13px`, padding card `var(--region-pad)`. Vùng nội dung vẫn thoáng nhờ khoảng cách region tối thiểu `16px`. |
| **Motion** | `4/10` | Nhanh, dứt khoát: `--motion-fast: 140ms`, ease `cubic-bezier(.2,.75,.25,1)`. Hoạt ảnh trang trí (sheen, sọc lửa, pulse) tắt hoàn toàn khi `prefers-reduced-motion: reduce`. |

Kiến trúc: **App Shell** — Rail cố định (nhóm cha) + Cột trang (con) + TopBar tinh gọn + Main cuộn độc lập.

## 2. Hệ token 3 lớp (DTCG)

```
primitive  →  semantic (6 theme)  →  component
   (--p-*)      (--bg, --panel, …)     (--scrim, --btn-inner-hi, …)
```

- **Lớp 1 `primitive`**: bảng màu thô (`--p-navy-800`, `--p-gold-400`, …), gradient lửa `--p-fire`, họ chữ. Không dùng trực tiếp ngoài file token/theme, trừ khi cần một màu trung tính (`--p-white`, `--p-black`).
- **Lớp 2 `semantic`**: mỗi theme một khối. `light` là mặc định trong `:root` (`styles/tokens.css`); `dark`, `cyber`, `cinema`, `contrast`, `simple` ghi đè trong `styles/themes.css` qua `:root[data-theme=…]`.
- **Lớp 3 `component`**: token độc lập theme cho scrim, bóng đổ, viền trong Anime Studio, trạng thái rail, workflow, phụ đề.
- **`space` / `motion`**: thang khoảng cách `--space-1…8` (4/8/12/16/20/24/32/48px), hình học region (`--region-gap`, `--region-pad`, `--cut`, `--cut-sm`) và thời lượng chuyển động.

**Quy tắc vàng:** không ghi raw hex ngoài `styles/tokens.css` và `styles/themes.css`. Mọi màu trong component/page CSS phải qua biến semantic hoặc token component.

Đường ống đồng bộ: `tokens.json` → `styles/{tokens,themes}.css` → (task U4) `ui-native/src/theme.rs` qua `tools/sync_tokens_rust.py --check`. Hex 6 theme phải khớp 1:1 giữa CSS và Rust.

## 3. Chữ & biểu tượng

| Vai trò | Quy chuẩn |
|---|---|
| Thân bài | `13.5px / 1.5 var(--font-sans)` |
| Tiêu đề trang (`h2`, `.page-head`) | `21px`, `letter-spacing: -.02em`, `var(--font-display)` |
| Tiêu đề card (`h3`) | `14px`, `font-weight: 700` |
| Số liệu, bảng, đồng hồ, mã task | `font-variant-numeric: tabular-nums`; `var(--font-mono)` khi cần căn cột |
| Biểu tượng | 100% SVG stroke `24×24` qua `shell/Icon.jsx` — **không dùng emoji làm icon** |
| Ngôn ngữ hiển thị | `vi`, `en`, `zh` (mọi chuỗi qua `lang/*.json`) |

## 4. Khoảng cách region (bất biến >= 16px)

- `--region-gap: clamp(16px, 1.8vw, 22px)` và `--region-pad: clamp(16px, 1.8vw, 22px)` — **không bao giờ dưới 16px** ở mọi breakpoint `375 / 480 / 720 / 768 / 820 / 1024 / 1100 / 1440px`.
- `.wrap` là lưới `display: grid; gap: var(--region-gap)`; mọi khối region (card, KPI, studio, pipe, grid2/3) cách nhau bằng `--region-gap`.
- Ở `<= 720px` hai biến này khoá cứng `16px`. Không tràn ngang ở `375px`.

## 5. Sáu theme & tương phản WCAG

Đủ 6 theme: `light`, `dark`, `cyber`, `cinema`, `contrast`, `simple`. Mọi cặp chữ/nền đạt **AA >= 4.5:1**. Bảng màu đầy đủ trong `tokens.json` → `semantic.*`.

Hợp đồng `:hover` của nút (đã đo 24/24 đạt — xem `docs/specs/ui-v2/design-spec.md` §6): mọi `:hover` đổi **cả nền lẫn chữ** sang cặp token đối nghịch:

| Cặp | Nền hover | Chữ hover |
|---|---|---|
| `.btn`, `.icon-btn`, `.job-pill`, `.pal-item` | `--accent` | `--on-accent` |
| `.btn.primary` | `--go` (lửa, `140% 100%`, `100% 0`) | `--ink` |
| `.btn.accent` | `--accent2` | `--on-accent` |
| `.btn.danger` | `--err` | `--on-err` |
| `.react-btn`, `.notif-tab`, `.seg-btn`, `.col-item` | `--sel` | `--text` |
| `.bell-badge` | `--err` | `--on-err` (không hardcode `#fff`) |

## 6. Anime Studio (tự phẳng hoá)

Toàn bộ hiệu ứng trang trí bọc trong `:root:not([data-theme="simple"]):not([data-theme="contrast"])`:

- **Nút `.btn`**: vát góc `--cut` (`8px`, `.btn.sm` `6px`) bằng `clip-path`, ánh viền trong, hover sheen (`anime-sheen 520ms`), nhấn `translateY(1px) scale(.985)`.
- **Thanh lửa `.bar > i`**: cao `12px`, vát `5px`, vạch chia `25/50/75%`, sọc chéo chạy (`anime-stripes 900ms`), tia sáng đầu thanh. Biến thể `.indet` (trượt vô định), `.ok`, `.err`.
- **Card / KPI / Mascot Strip**: viền trên pha sáng + điểm nhấn HUD góc trái (`28×3px`, `--cue`).
- **Node / Edition Card**: vát `--cut`; `.node.run` viền sáng `--accent`.
- **Badge / Toast**: badge vát `--cut-sm` (`5px`); toast vát góc dưới-phải `8px`.

`simple` và `contrast` **tự động phẳng** (không vát, không sheen, không bóng). `prefers-reduced-motion: reduce` tắt mọi animation/transition, ẩn sheen, thanh vô định hiển thị tĩnh `width: 100%; opacity: .65`.

## 7. Aries Neko Mascot & thanh tiến trình

- Giữ đủ 6 reaction: `idle`, `work`, `success`, `error`, `sleep`, `wave`. **Không xoá/ẩn mascot** khi refactor.
- Khối `#mascot-strip` + thanh tiến trình tổng quan **chỉ đặt trong `OverviewPage`** — không gắn global lên đầu trang con.
- Thanh lửa `.bar > i` (Progress.jsx): trượt vô định khi thiếu `%`, điền khi có `%`, tĩnh khi reduced-motion.
- Mini mascot theo `tone` trong Toast & NotificationPanel; `<Empty>` dùng mascot `sleep`; logo Rail mascot `idle`.

## 8. App Shell & điều hướng

- **TopBar tinh gọn tối đa (4 phần tử)**: nút Menu/Thu gọn, Breadcrumb, JobPill, Chuông thông báo.
- **Tìm nhanh (`Ctrl+K`)** nằm trong Menu (Column + NavDrawer), không ở TopBar.
- **Theme (6), Layout, Sáng/Tối, Ngôn ngữ** gom vào **Settings**.
- Khi `.app.fold` hoặc mobile `<= 720px`: ẩn **cả Rail + Column** vào **1 nút Menu** mở `NavDrawer` slide-over (`width: min(300px, 86vw)`), có nút ghim mở lại.
- Thông báo kép: `ToastStack` góc dưới-phải + `NotificationBell`/panel, cả hai tô màu theo `tone` (`ok/warn/err/info`) kèm mini mascot.

## 9. Workflow kéo thả

Giữ cả **Canvas kéo thả** (mặc định, dây nối SVG) và **Danh sách**, chuyển đổi ngay trên `WorkflowToolbar`.

## 10. Hai bẫy CSS nghiêm trọng (không được tái phạm)

1. **`.wf-drag` vs Anime Studio**: KHÔNG đặt `position: relative` hay `clip-path` lên `.wf-drag`. Chỉ áp style card/clip lên `.node` bên trong; `.wf-drag` giữ `position: absolute; overflow: visible` để không cắt chấm cổng `.port.in/.out`. Gọi `requestAnimationFrame(drawWfEdges)` khi quay lại tab Workflow.
2. **Specificity `:hover` của `.btn.primary`**: `.btn:hover:not(:disabled)` `(0,3,0)` đè `.btn.primary` `(0,2,0)`. Bắt buộc khai báo lại `background: var(--go); background-size: 140% 100%; background-position: 100% 0; color: var(--ink); border-color: transparent; filter: brightness(1.06);` trong `.btn.primary:hover:not(:disabled)`.

## 11. Kiến trúc CSS 5 lớp

`frontend/src/styles.css` chỉ là entrypoint, import đúng thứ tự:

```css
@import "./styles/tokens.css";      /* primitive + semantic light + space + motion + component */
@import "./styles/themes.css";     /* 5 theme ghi đè: dark, cyber, cinema, contrast, simple */
@import "./styles/base.css";       /* reset, typography, focus-visible, reduced-motion */
@import "./styles/layout.css";     /* App Shell, rail, column, top bar, region, responsive */
@import "./styles/components.css"; /* card, button, form, badge, table, dialog, toast, notif, workflow, Anime Studio */
```

Kiểm tra token: `node design-system/scripts/validate-tokens.cjs` (đủ 6 theme, 3 lớp, không thiếu CSS var, tương phản >= 4.5:1, hex khớp `tokens.json`).

## 12. Bảo mật & local-first

- Chạy-local mặc định: không Google Fonts, CDN icon, analytics hay URL mạng ngoài trong CSS/HTML/JS.
- CẤM `innerHTML`, `dangerouslySetInnerHTML`, `eval`. Dựng DOM/SVG bằng JSX.
- Giữ CSP/loopback, không đổi host `{{…}}`, không đọc cookie trình duyệt.
- Hành động nhạy cảm (đăng bài, xoá, ghi đè) phải có xác nhận người dùng.