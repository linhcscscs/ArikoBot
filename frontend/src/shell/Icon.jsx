/* The frame's line icons (24 box, drawn with the stroke): one path each, as in the mockup.
   Every icon of the UI comes from here — zero emoji (code-rules §3). */
export const I = {
  search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4',
  panel: 'M4 5h16v14H4zM9 5v14',
  chat: 'M4 5h16v11H9l-5 4z',
  sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M2 12h2M20 12h2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4',
  moon: 'M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z',
  chev: 'M9 6l6 6-6 6',
  film: 'M4 4h16v16H4zM8 4v16M16 4v16M4 9h4M4 15h4M16 9h4M16 15h4',
  image: 'M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15.5 9.5h.01',
  /* U1: the icon set every page may use (ui-and-rust-installer-plan.md, task U1) */
  menu: 'M4 7h16M4 12h16M4 17h16',
  bell: 'M6 10a6 6 0 1 1 12 0c0 4 2 5 2 5H4s2-1 2-5zM10 19a2 2 0 0 0 4 0',
  play: 'M8 5l11 7-11 7z',
  stop: 'M7 7h10v10H7z',
  plus: 'M12 5v14M5 12h14',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6',
  edit: 'M4 20h4L20 8l-4-4L4 16zM14 6l4 4',
  download: 'M12 4v11M7 10l5 5 5-5M4 20h16',
  upload: 'M12 16V4M7 9l5-5 5 5M4 20h16',
  refresh: 'M20 12a8 8 0 1 1-2.3-5.7M20 4v4h-4',
  check: 'M5 13l4 4L19 7',
  alert: 'M12 4l9 16H3zM12 10v4M12 17h.01',
  info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 8h.01',
  close: 'M6 6l12 12M18 6L6 18',
  copy: 'M9 9h11v11H9zM4 15V4h11',
  filter: 'M4 5h16l-6 8v5l-4 2v-7z',
  settings: 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.2 2.2M16.9 16.9l2.2 2.2M4.9 19.1l2.2-2.2M16.9 7.1l2.2-2.2',
  /* C3: capture & screen recorder icons */
  camera: 'M4 7h4l2-2h4l2 2h4v12H4zM12 10a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z',
  record: 'M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10z',
  pause: 'M8 5h3v14H8zM13 5h3v14h-3z',
  monitor: 'M3 5h18v12H3zM8 21h8M12 17v4',
  window: 'M3 5h18v14H3zM3 9h18',
  mic: 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM6 11a6 6 0 0 0 12 0M12 17v4M9 21h6',
  crop: 'M6 2v14h14M2 6h14v14',
};

/* <Icon d={I.sun} /> stays as before; with a label the picture is announced (role="img"), without one it is decoration.
   base.css pins svg.i at 18px, so an explicit size also goes inline to win; the default keeps the contextual sizes
   (crumb 14px, rail 20px) that the layout gives it. */
export const Icon = ({ d, size = 18, label, className = '' }) =>
  <svg className={('i ' + className).trim()} viewBox="0 0 24 24" width={size} height={size} focusable="false"
    {...(size !== 18 ? { style: { width: size, height: size } } : {})}
    {...(label ? { role: 'img', 'aria-label': label } : { 'aria-hidden': 'true' })}><path d={d} /></svg>;
