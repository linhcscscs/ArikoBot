/* what a naming pattern will look like, with made-up values */
const two = n => String(n).padStart(2, '0');
export function namePreview(pattern) {
  const d = new Date();
  return (pattern || '{name}.{lang}').replace(/\{name\}/g, 'phim').replace(/\{lang\}/g, 'vi').replace(/\{type\}/g, 'srt')
    .replace(/\{date\}/g, '' + d.getFullYear() + two(d.getMonth() + 1) + two(d.getDate()))
    .replace(/\{time\}/g, two(d.getHours()) + two(d.getMinutes()) + two(d.getSeconds())).replace(/\{job\}/g, 'a1b2c3d4e5f6') + '.srt';
}

