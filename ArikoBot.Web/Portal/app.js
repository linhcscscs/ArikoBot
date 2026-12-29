// The visitor's page. Everything shown goes in as text, never as markup.
const WORDS = {
  code: ['Mã mời', 'Invite code', '邀请码'], enter: ['Vào', 'Sign in', '登录'], leave: ['Thoát', 'Sign out', '退出'], hello: ['Xin chào', 'Hello', '你好'],
  what: ['Bạn muốn dịch gì?', 'What to translate?', '要翻译什么？'], video: ['Video hoặc âm thanh', 'Video or audio', '视频或音频'], images: ['Ảnh, trang truyện', 'Pictures, comic pages', '图片、漫画页'],
  file: ['Chọn file', 'Choose files', '选择文件'], from: ['Ngôn ngữ gốc', 'From', '原文语言'], to: ['Dịch sang', 'To', '翻译为'], auto: ['Tự nhận', 'Detect', '自动识别'],
  burn: ['Chèn phụ đề vào video', 'Put the subtitles on the video', '将字幕嵌入视频'], kind: ['Kiểu ảnh', 'Kind of picture', '图片类型'],
  comic: ['Truyện tranh', 'Comic', '漫画'], photo: ['Ảnh thường', 'Photo', '照片'], document: ['Tài liệu', 'Document', '文档'],
  send: ['Gửi và dịch', 'Send and translate', '上传并翻译'], mine: ['Việc của bạn', 'Your jobs', '你的任务'], empty: ['Chưa có việc nào.', 'Nothing yet.', '暂无任务。'],
  queued: ['Đang chờ', 'Waiting', '排队中'], running: ['Đang làm', 'Working', '处理中'], done: ['Xong', 'Done', '完成'], error: ['Không làm được file này', 'This file could not be done', '无法处理此文件'],
  remove: ['Xoá', 'Delete', '删除'], limits: ['Tối đa {0} MB mỗi lần gửi. Còn {1} lượt hôm nay. Kết quả bị xoá sau {2} giờ.', 'Up to {0} MB per upload. {1} jobs left today. Results are deleted after {2} hours.', '每次最多上传 {0} MB。今天还可提交 {1} 次。结果将在 {2} 小时后删除。'],
  e_code: ['Mã mời không đúng.', 'Wrong invite code.', '邀请码错误。'], e_later: ['Thử sai quá nhiều lần. Đợi 15 phút.', 'Too many wrong tries. Wait 15 minutes.', '尝试次数过多，请 15 分钟后再试。'],
  e_daily: ['Đã hết lượt hôm nay.', 'No jobs left today.', '今日次数已用完。'], e_busy: ['Đang có việc chạy. Đợi xong rồi gửi tiếp.', 'A job is still running. Send the next one when it is done.', '仍有任务在运行，请稍后再提交。'],
  e_large: ['File quá lớn.', 'The file is too large.', '文件过大。'], e_type: ['Không nhận loại file này.', 'This kind of file is not accepted.', '不支持此文件类型。'],
  e_starting: ['Máy chủ đang khởi động, thử lại sau.', 'The server is starting, try again shortly.', '服务器正在启动，请稍后再试。'], e_other: ['Không gửi được. Thử lại.', 'That did not work. Try again.', '操作失败，请重试。'],
};
const LANGS = [['vi', 'Tiếng Việt'], ['en', 'English'], ['zh', '中文'], ['ja', '日本語'], ['ko', '한국어'], ['fr', 'Français'], ['de', 'Deutsch'], ['es', 'Español'], ['ru', 'Русский'], ['th', 'ไทย'], ['id', 'Indonesia'], ['pt', 'Português'], ['it', 'Italiano']];
const $ = id => document.getElementById(id);
let ui = localStorage.getItem('lang') || { vi: 'vi', zh: 'zh' }[navigator.language.slice(0, 2)] || 'en', timer, me;
const t = (key, ...values) => WORDS[key][['vi', 'en', 'zh'].indexOf(ui)].replace(/\{(\d)\}/g, (_, i) => values[i]);
const say = key => { $('msg').textContent = key ? t(WORDS['e_' + key] ? 'e_' + key : 'e_other') : ''; };
const make = (tag, text) => { const e = document.createElement(tag); e.textContent = text; return e; };

function options(select, list, keep) {
  select.replaceChildren(...list.map(([value, label]) => new Option(label, value)));
  select.value = keep;
}
function words() {
  document.documentElement.lang = $('ui').value = ui;
  for (const e of document.querySelectorAll('[data-t]')) e.textContent = t(e.dataset.t);
  options($('src'), [['', t('auto')], ...LANGS], $('src').value || '');
  options($('tgt'), LANGS, $('tgt').value || (ui === 'vi' ? 'vi' : ui));
  if (me) show();
}

function show() {
  $('hello').textContent = `${t('hello')}, ${me.name}.`;
  $('limits').textContent = t('limits', me.maxMb, me.left, me.keepHours);
  $('jobs').replaceChildren(...(me.jobs.length ? me.jobs.map(j => {
    const li = make('li', ''), head = make('div', `${j.name} → ${j.tgt}: ${t(j.status)}${j.status === 'running' && j.percent != null ? ` ${j.percent}%` : ''} `);
    const remove = make('button', t('remove'));
    remove.className = 'quiet';
    remove.onclick = async () => { await call(`api/jobs/${j.id}`, { method: 'DELETE' }); refresh(); };
    head.append(remove);
    li.append(head, ...(j.status === 'done' ? j.files.map(name => { const a = make('a', name); a.href = `api/jobs/${j.id}/files/${encodeURIComponent(name)}`; a.download = ''; return a; }) : []));
    return li;
  }) : [make('li', t('empty'))]));
}

const call = (url, options = {}) => fetch(url, { ...options, headers: { 'X-Portal': '1', ...options.headers } });

async function refresh() {
  clearTimeout(timer);
  const r = await call('api/me').catch(() => null);
  if (r?.status === 401) { me = null; $('signin').hidden = false; $('inside').hidden = true; return; }
  if (r?.ok) {
    me = await r.json();
    $('signin').hidden = true; $('inside').hidden = false;
    show();
  }
  timer = setTimeout(refresh, me?.jobs.some(j => j.status === 'running' || j.status === 'queued') ? 3000 : 15000);
}

$('signin').onsubmit = async e => {
  e.preventDefault();
  const r = await call('api/login', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: $('code').value }) });
  say(r.ok ? '' : (await r.json().catch(() => ({}))).error || 'other');
  if (r.ok) { $('code').value = ''; refresh(); }
};
$('out').onclick = async () => { await call('api/logout', { method: 'POST' }); refresh(); };

function kind() {
  const video = $('what').value === 'video';
  $('file').multiple = !video;
  $('file').accept = video ? '.mp4,.mov,.m4v,.m4a,.mkv,.webm,.avi,.wav,.mp3,.ogg,.flac' : '.png,.jpg,.jpeg,.webp';
  $('file').value = '';
  $('burn-row').hidden = !video;
  $('kind-row').hidden = video;
}
$('what').onchange = kind;

// XMLHttpRequest, not fetch: it reports how much of the upload has gone
$('upload').onsubmit = e => {
  e.preventDefault();
  const body = new FormData();
  for (const f of $('file').files) body.append('file', f);
  body.append('src', $('src').value); body.append('tgt', $('tgt').value); body.append('kind', $('kind').value);
  if ($('burn').checked) body.append('burn', '1');
  if ([...$('file').files].reduce((n, f) => n + f.size, 0) > me.maxMb * 1e6) return say('large');
  const x = new XMLHttpRequest();
  x.open('POST', 'api/' + $('what').value);
  x.setRequestHeader('X-Portal', '1');
  x.upload.onprogress = p => { $('sending').value = 100 * p.loaded / p.total; };
  x.onloadend = () => {
    $('send').disabled = false; $('sending').hidden = true;
    let error = 'other';
    try { error = JSON.parse(x.responseText).error; } catch { /* no answer */ }
    say(x.status === 200 ? '' : error);
    if (x.status === 200) $('file').value = '';
    refresh();
  };
  $('send').disabled = true; $('sending').hidden = false; $('sending').value = 0; say('');
  x.send(body);
};

$('ui').onchange = () => { ui = $('ui').value; localStorage.setItem('lang', ui); say(''); words(); };
kind(); words(); refresh();
