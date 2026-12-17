// Settings page: pages grouped in the left menu (chat / look / app), one page at a time. Every change is saved at
// once (page storage + the host's file); the overlay picks it up through the storage event. Texts go through FC.t
// (the keys are Ukrainian).
(async () => {
  await FC.ready;
  const t = FC.t;
  const main = document.getElementById('main'), nav = document.getElementById('nav');
  let s = FC.load();
  // Rows that depend on another setting: greyed out with a note (`when`) or hidden (`showIf`); kept current on every change.
  const deps = [];
  const set = (k, v) => { s[k] = v; FC.save(s); syncDeps(); if (k.startsWith('ui')) theme(); };
  // Window theme, at once; the host colours the title bar to match. win — the Windows accent and mode from /state.
  let win = {}, caption = '';
  function theme() {
    FC.s = s;
    drawThemes();
    const c = FC.applyTheme(win);
    const v = `${c.bg.slice(1)},${c.fg.slice(1)},${c.light ? 1 : 0}`;
    if (v !== caption) { caption = v; FC.host('caption', v); }
    for (const b of document.querySelectorAll('.themes button')) b.classList.toggle('on', b.dataset.k === (s.uiTheme || 'hole'));
  }
  // Reload only once the settings file has the last change, or the page would read the older file back.
  const reload = () => FC.flush().then(() => location.reload());
  const syncDeps = () => deps.forEach(([r, cond, note, hide]) => {
    const on = !!cond();
    if (hide) { r.hidden = !on; return; }
    r.classList.toggle('off', !on);
    let n = r.querySelector('.offnote');
    if (!on && note) { if (!n) { n = el('<em class="offnote"></em>'); r.querySelector('label').appendChild(n); } n.textContent = t(note); } else n?.remove();
  });
  const when = (r, cond, note) => { deps.push([r, cond, note, false]); return r; };
  const showIf = (r, cond) => { deps.push([r, cond, '', true]); return r; };
  // Keys of the controls on the page being built, for its "reset" button.
  let pageKeys = [];
  const uses = (...k) => pageKeys.push(...k);
  const el = (html) => { const tp = document.createElement('template'); tp.innerHTML = html.trim(); return tp.content.firstChild; };
  const esc = (v) => String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
  document.documentElement.lang = FC.lang();
  document.title = t('Foldback Chat — налаштування');

  // Controls -------------------------------------------------------------
  const row = (label, hint, ctl) => { const r = el(`<div class="row"><label>${esc(t(label))}${hint ? `<small>${esc(t(hint))}</small>` : ''}</label><div class="ctl"></div></div>`); r.querySelector('.ctl').append(...[].concat(ctl)); return r; };
  const text = (k, ph = '') => { uses(k); const i = el(`<input type="text" value="${esc(s[k])}" placeholder="${esc(ph)}">`); i.onchange = () => set(k, i.value.trim()); return i; };
  const area = (k) => { uses(k); const i = el(`<textarea>${esc(s[k])}</textarea>`); i.onchange = () => set(k, i.value); return i; };
  const check = (k) => { uses(k); const i = el('<input type="checkbox">'); i.checked = !!s[k]; i.onchange = () => set(k, i.checked); return i; };
  const labelled = (ctl, label) => { const l = el('<label class="chk"></label>'); l.append(ctl, label); return l; };
  const color = (k) => { uses(k); const i = el(`<input type="color" value="${esc(s[k])}">`); i.oninput = () => set(k, i.value); return i; };
  const select = (k, opts) => { uses(k); const i = el(`<select>${opts.map(([v, txt]) => `<option value="${esc(v)}" ${String(s[k]) === String(v) ? 'selected' : ''}>${esc(t(txt))}</option>`).join('')}</select>`); i.onchange = () => set(k, isNaN(+i.value) || i.value === '' ? i.value : +i.value); return i; };
  const range = (k, min, max, step, fmt = (v) => v) => {
    uses(k);
    const i = el(`<input type="range" min="${min}" max="${max}" step="${step}" value="${s[k]}">`), v = el(`<span class="val">${fmt(s[k])}</span>`);
    i.oninput = () => { set(k, +i.value); v.textContent = fmt(+i.value); };
    return [i, v];
  };
  const button = (txt, f, cls = '', ic = '') => { const b = el(`<button class="${cls}">${ic ? ic + ' ' : ''}${esc(t(txt))}</button>`); b.onclick = f; return b; };
  const pct = (v) => Math.round(v * 100) + '%';
  const px = (v) => v + ' px';
  const sec = (v) => t('{n} с', { n: v });
  const fonts = Object.entries(FC.FONTS).map(([k, v]) => [k, v[1]]);
  const weights = [[300, 'Тонка'], [400, 'Звичайна'], [500, 'Середня'], [600, 'Напівжирна'], [700, 'Жирна']];

  // Menu icons: 24-unit outline glyphs, drawn with the text colour.
  const ICONS = {
    channels: '<circle cx="12" cy="12" r="2"/><path d="M16.2 7.8a6 6 0 0 1 0 8.4M7.8 16.2a6 6 0 0 1 0-8.4M19 5a10 10 0 0 1 0 14M5 19A10 10 0 0 1 5 5"/>',
    messages: '<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>',
    highlights: '<path d="m12 3 1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9z"/><path d="M19 16v5M16.5 18.5h5"/>',
    people: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M16 4.5a3.5 3.5 0 0 1 0 7M18 14.2a6.5 6.5 0 0 1 3.5 5.8"/>',
    sounds: '<path d="M11 5 6 9H3v6h3l5 4z"/><path d="M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13"/>',
    filters: '<path d="M3 5h18l-7 8.5V20l-4-2v-4.5z"/>',
    tts: '<path d="M4 5h11a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H9l-4 4v-4H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z"/><path d="M19.5 8a5 5 0 0 1 0 6M22 6a8.5 8.5 0 0 1 0 10"/>',
    names: '<path d="M3 12V4h8l10 10-8 8z"/><circle cx="7.5" cy="8.5" r="1.3"/>',
    emotes: '<circle cx="12" cy="12" r="9"/><path d="M8.5 14.5a4.5 4.5 0 0 0 7 0M9 9.5h.01M15 9.5h.01"/>',
    colors: '<path d="M12 3a9 9 0 1 0 0 18c1 0 1.8-.8 1.8-1.8 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-1 .8-1.8 1.8-1.8H17a4 4 0 0 0 4-4c0-4.4-4-8-9-8z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10.5" cy="7" r="1"/><circle cx="15" cy="7.5" r="1"/>',
    text: '<path d="M4 7V4h16v3M9 20h6M12 4v16"/>',
    background: '<path d="m12 3 9 5-9 5-9-5z"/><path d="m3 13 9 5 9-5"/>',
    header: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18"/>',
    window: '<path d="M12 3v18M3 12h18M12 3l-2.5 2.5M12 3l2.5 2.5M12 21l-2.5-2.5M12 21l2.5-2.5M3 12l2.5-2.5M3 12l2.5 2.5M21 12l-2.5-2.5M21 12l-2.5 2.5"/>',
    keys: '<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>',
    general: '<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>',
    about: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
    obs: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3"/>',
    test: '<path d="M9 3h6M10 3v6l-5 9a2 2 0 0 0 1.7 3h10.6a2 2 0 0 0 1.7-3l-5-9V3"/>',
  };
  const icon = (k) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${ICONS[k] || ''}</svg>`;

  const pages = [];
  const group = (title) => nav.appendChild(el(`<div class="grp">${esc(t(title))}</div>`));
  const page = (id, title, rows, onReset) => {
    const sec_ = el(`<section id="${id}"><h2><span>${esc(t(title))}</span></h2></section>`);
    const keys = pageKeys;
    pageKeys = [];
    if (keys.length || onReset) {
      const b = button('Скинути', () => {
        if (!confirm(t('Скинути «{p}» до типових?', { p: t(title) }))) return;
        for (const k of keys) s[k] = structuredClone(FC.DEF[k]);
        FC.save(s);
        Promise.resolve(onReset && onReset()).then(reload);
      }, 'reset');
      sec_.querySelector('h2').appendChild(b);
    }
    rows.forEach((r) => sec_.appendChild(r));
    main.appendChild(sec_);
    const a = el(`<a href="#${id}">${icon(id)}<span>${esc(t(title))}</span></a>`);
    a.onclick = (e) => { e.preventDefault(); show(id); };
    nav.appendChild(a);
    pages.push([id, sec_, a]);
  };
  const show = (id) => {
    for (const [pid, sec_, a] of pages) { sec_.hidden = pid !== id; a.classList.toggle('on', pid === id); }
    try { localStorage.setItem('fc.page', id); } catch { /* storage unavailable */ }
    scrollTo(0, 0);
  };

  // ===== Chat ===========================================================
  group('Чат');

  const twSt = el('<span class="pill"><i></i><span></span></span>'), ytSt = el('<span class="pill"><i></i><span></span></span>'), kkSt = el('<span class="pill"><i></i><span></span></span>'), donSt = el('<span class="pill"><i></i><span></span></span>'), fbSt = el('<span class="pill"><i></i><span></span></span>');
  page('channels', 'Канали', [
    row('Twitch', 'нік каналу; чат читається як гість, без пароля', [check('twitchOn'), text('twitch', t('нік')), twSt]),
    row('YouTube', '@нік каналу, посилання на трансляцію або ID відео; ефір шукається сам раз на хвилину', [check('ytOn'), text('youtube', '@channel'), ytSt]),
    ...(FC.KICK ? [row('Kick', 'нік каналу або посилання на нього; чат читається як гість, без входу', [check('kickOn'), text('kick', t('нік')), kkSt])] : []),
    row('Donatello', 'посилання на віджет Donatello — донати з’являються в чаті та в сповіщеннях', [text('donUrl', 'https://donatello.to/widget/…/token/…'), donSt]),
    row('Twitch Alert Box', 'посилання на віджет Alert Box із dashboard.twitch.tv — фолови з’являються в сповіщеннях', [text('alertBoxUrl', 'https://dashboard.twitch.tv/widgets/alertbox#…'), fbSt]),
  ]);
  setInterval(() => {
    for (const [p, k] of [[twSt, 'tw'], [ytSt, 'yt'], [kkSt, 'kk'], [donSt, 'don'], [fbSt, 'fb']]) {
      const v = (localStorage.getItem('fc.status.' + k) || 'off').split('|');
      p.className = 'pill ' + v[0];
      p.lastChild.textContent = FC.statusText(v[0], v[1]);
    }
  }, 1000);

  page('messages', 'Повідомлення', [
    row('Скільки показувати', 'історія — 200 останніх: у відкріпленому чаті її гортає коліщатко', range('maxMsgs', 3, 40, 1)),
    row('Зникати через', 'кожне повідомлення зникає через стільки секунд', range('fade', 0, 120, 5, (v) => (v ? sec(v) : t('ніколи')))),
    row('Ховати чат, коли тихо', 'весь чат з’являється з новим повідомленням і ховається, якщо стільки секунд нових немає', range('idleHide', 0, 300, 5, (v) => (v ? sec(v) : t('ніколи')))),
    row('Нові зверху', 'інакше нові з’являються знизу', check('newestTop')),
    row('Відповіді', 'над відповіддю — кому відповідають і на що', check('showReplies')),
    row('Затримка показу', 'повідомлення з’являються через стільки секунд; видалене модератором за цей час не з’явиться зовсім', range('delay', 0, 10, 1, (v) => (v ? sec(v) : t('без затримки')))),
    row('Недавні повідомлення при запуску', 'одразу показати чат, що був до запуску; для Twitch — через сторонній сервіс recent-messages.robotty.de (йому передається назва каналу)', check('history')),
  ]);

  const bannedOn = () => !!String(s.banned || '').trim();
  page('filters', 'Фільтри', [
    row('Ховати ботів', 'повідомлення ботів зі списку нижче', check('hideBots')),
    when(row('Боти', 'ніки через кому', area('bots')), () => s.hideBots, 'діє, коли ввімкнено «Ховати ботів»'),
    row('Ховати команди', 'повідомлення, що починаються з «!»', check('hideCommands')),
    row('Ховати посилання', 'повідомлення з адресами сайтів', check('hideLinks')),
    row('Ігнорувати людей', 'ніки через кому — їх не буде видно й чутно', area('ignore')),
    row('Заборонені слова', 'через кому, цілі слова будь-яким регістром; * у кінці — будь-яке закінчення', area('banned')),
    when(row('Що робити із забороненими', '', select('bannedMode', [['mask', 'Заміняти крапками'], ['hide', 'Ховати все повідомлення']])), bannedOn, 'список заборонених слів порожній'),
    row('Згортати повтори', 'той самий текст протягом 30 с — «×2» біля першого повідомлення замість нового', check('repeats')),
    row('Спільний чат Twitch', 'повідомлення з інших каналів, коли кілька стрімерів ведуть один чат (Shared Chat)', select('shared', [['mark', 'Показувати з назвою каналу'], ['plain', 'Показувати як звичайні'], ['hide', 'Ховати']])),
  ]);

  page('highlights', 'Підсвічування', [
    row('Згадки', 'слова через кому: твій нік, ім’я — повідомлення з ними світяться й мають свій звук; порожньо — нік каналу Twitch', area('mentions')),
    row('Свої слова', 'через кому: будь-які слова, які не хочеш пропустити, — світяться й звучать, як згадки, і діють разом із ніком каналу', area('hlWords')),
    row('Новачки', 'перше повідомлення людини на каналі', check('hlFirst')),
    row('Модератори', 'повідомлення модераторів — кольором їхнього ніку', check('hlMods')),
    row('Події', 'підписки, спонсорство, рейди, біти, суперчати', check('hlEvents')),
    row('Бали каналу', '«виділене повідомлення» й оголошення — тло кольору ніку; нагорода з текстом — значок біля ніку', check('hlPoints')),
    row('Як підсвічувати', '', select('hlStyle', [['ring', 'Рамка'], ['glow', 'Світіння'], ['bar', 'Смужка зліва'], ['tint', 'Тло']])),
    row('Колір підсвічування', 'згадки, ніки в режимі «Один колір», позначка «наживо»', color('accent')),
  ]);

  const plist = el('<div class="plist"></div>');
  const savePeople = () => set('people', s.people);
  const drawPeople = () => {
    s.people = Array.isArray(s.people) ? s.people : [];
    const rows = s.people.map((p, i) => {
      const r = el(`<div class="prow"><input type="text" placeholder="${esc(t('нік'))}" value="${esc(p.login)}"><input type="checkbox" title="${esc(t('свій колір'))}" ${p.color ? 'checked' : ''}><input type="color" value="${esc(p.color || '#3cc6dc')}"><input type="text" placeholder="${esc(t('позначка'))}" maxlength="16" value="${esc(p.mark)}"><input type="text" class="note" placeholder="${esc(t('нотатка'))}" maxlength="80" value="${esc(p.note)}"></div>`);
      const [login, useColor, col, mark, note] = r.querySelectorAll('input');
      login.onchange = () => { p.login = login.value.trim().replace(/^@/, ''); savePeople(); };
      useColor.onchange = () => { p.color = useColor.checked ? col.value : ''; savePeople(); };
      col.oninput = () => { useColor.checked = true; p.color = col.value; savePeople(); };
      mark.onchange = () => { p.mark = mark.value.trim(); savePeople(); };
      note.onchange = () => { p.note = note.value.trim(); savePeople(); };
      r.appendChild(button('✕', () => { s.people.splice(i, 1); savePeople(); drawPeople(); }, 'danger'));
      return r;
    });
    plist.replaceChildren(...rows, button('Додати', () => { s.people.push({ login: '', color: '', mark: '', note: '' }); savePeople(); drawPeople(); plist.querySelector('.prow:last-of-type input')?.focus(); }));
  };
  drawPeople();
  uses('people');
  page('people', 'Люди', [
    row('Свої кольори, позначки й нотатки', 'нік — як у чаті Twitch або ім’я на YouTube; галочка — свій колір ніку; позначка — коротке слово біля ніку; нотатку видно лише в доці OBS', plist),
  ]);

  const sndRow = (ev, label, hint) => {
    const sel = el(`<select>${[['off', 'Без звуку'], ...Object.entries(FC.SOUNDS).map(([k, v]) => [k, v.name]), ['custom', 'Свій файл…']].map(([v, txt]) => `<option value="${v}" ${s.snd[ev] === v ? 'selected' : ''}>${esc(t(txt))}</option>`).join('')}</select>`);
    const file = el('<input type="file" accept="audio/*" style="display:none">');
    const vol = el(`<input type="range" min="0" max="1" step="0.05" value="${s.vol[ev]}" style="width:120px">`);
    const vv = el(`<span class="val">${pct(s.vol[ev])}</span>`);
    const other = button('Інший файл…', () => file.click());
    const sync = () => { other.hidden = s.snd[ev] !== 'custom'; };
    // "Own file" is chosen only once a file is in: cancelling the file dialog keeps the sound that was there.
    sel.onchange = () => {
      if (sel.value === 'custom' && !localStorage.getItem('fc.snd.' + ev)) { sel.value = s.snd[ev]; file.click(); return; }
      s.snd[ev] = sel.value; FC.save(s); sync();
    };
    file.onchange = () => {
      const f = file.files[0];
      if (!f) return;
      if (f.size > 1.5e6) { alert(t('Файл завеликий: до 1,5 МБ.')); return; }
      const r = new FileReader();
      r.onload = () => { try { localStorage.setItem('fc.snd.' + ev, r.result); FC.store('snd.' + ev, r.result); s.snd[ev] = 'custom'; sel.value = 'custom'; FC.save(s); sync(); } catch { alert(t('Не вдалося зберегти файл.')); } };
      r.readAsDataURL(f);
    };
    vol.oninput = () => { s.vol[ev] = +vol.value; vv.textContent = pct(+vol.value); FC.save(s); };
    sync();
    return row(label, hint, [sel, vol, vv, button('▶', () => { FC.s = s; FC.play(ev, true); }), other, file]);
  };
  uses('snd', 'vol');
  page('sounds', 'Звуки', [
    row('Без звуку', 'усі звуки й озвучення разом; є й гаряча клавіша', check('mute')),
    row('Загальна гучність', 'звуки чує лише той, хто сидить за ПК; лише джерело сповіщень в OBS грає звук події', range('volume', 0, 1, 0.05, pct)),
    sndRow('msg', 'Нове повідомлення', ''),
    sndRow('first', 'Новачок у чаті', ''),
    sndRow('mention', 'Згадка', ''),
    sndRow('event', 'Події', 'підписки, спонсорство, рейди, біти, суперчати'),
    when(row('Пауза між звуками', 'для звичайних повідомлень: частіше — тиша', range('cooldown', 0, 20, 1, sec)), () => s.snd.msg !== 'off', 'звук нових повідомлень вимкнено'),
    row('Без звуку на свої повідомлення', 'свої — від твого каналу; на YouTube — від власника каналу', check('quietOwn')),
  ]);

  // Reading aloud: the Windows voices the page sees (they may come a moment after load).
  const voiceSel = el('<select></select>');
  const drawVoices = () => {
    const vs = window.speechSynthesis ? speechSynthesis.getVoices() : [];
    voiceSel.replaceChildren(el(`<option value="">${esc(t('Як у мови програми'))}</option>`), ...vs.map((v) => { const o = document.createElement('option'); o.value = v.name; o.textContent = `${v.name} · ${v.lang}`; o.selected = v.name === s.ttsVoice; return o; }));
  };
  drawVoices();
  if (window.speechSynthesis) speechSynthesis.onvoiceschanged = drawVoices;
  voiceSel.onchange = () => set('ttsVoice', voiceSel.value);
  uses('ttsVoice');
  const ttsOn = () => s.tts, ttsNote = 'озвучення вимкнено';
  const sayTest = () => {
    if (!window.speechSynthesis) return;
    speechSynthesis.cancel();
    const u = new SpeechSynthesisUtterance((s.ttsName ? 'Lyalka: ' : '') + t('привіт! як полювання?'));
    const v = speechSynthesis.getVoices().find((x) => x.name === s.ttsVoice);
    if (v) u.voice = v; else u.lang = FC.lang();
    u.rate = s.ttsRate; u.volume = Math.min(1, s.ttsVol * s.volume / 0.6);
    speechSynthesis.speak(u);
  };
  page('tts', 'Озвучення', [
    row('Читати повідомлення вголос', 'голосами Windows; чує лише той, хто сидить за ПК', check('tts')),
    when(row('Що читати', 'усе підряд у жвавому чаті набридає — краще лише важливе', [labelled(check('ttsMentions'), t('Згадки')), labelled(check('ttsFirst'), t('Новачки')), labelled(check('ttsEvents'), t('Події')), labelled(check('ttsPeople'), t('Люди зі списку')), labelled(check('ttsAll'), t('Усі повідомлення'))]), ttsOn, ttsNote),
    when(row('Читати нік', 'перед текстом — хто пише', check('ttsName')), ttsOn, ttsNote),
    when(row('Голос', '', [voiceSel, button('Прослухати', sayTest)]), ttsOn, ttsNote),
    when(row('Швидкість', '', range('ttsRate', 0.5, 2, 0.1, (v) => v.toFixed(1) + '×')), ttsOn, ttsNote),
    when(row('Гучність', 'разом із загальною гучністю звуків', range('ttsVol', 0, 1, 0.05, pct)), ttsOn, ttsNote),
    when(row('Найдовший текст', 'довше — обрізається; посилання й емоути не читаються', range('ttsMax', 40, 400, 10, (v) => t('{n} знаків', { n: v }))), ttsOn, ttsNote),
  ]);

  // ===== Look ===========================================================
  group('Вигляд');

  // Ready looks: the look keys go back to the defaults, then the preset's own values.
  const LOOK = ['style', 'letter', 'font', 'emoteSize', 'showPlatform', 'showBadges', 'badgeStyle', 'showTime', 'fontName', 'fontText', 'nameUpper', 'nameWeight', 'textWeight', 'outline', 'accent', 'text', 'nameMode', 'cardColor', 'cardT', 'panelColor', 'panelT', 'cardRadius', 'gap', 'showHeader', 'hdrSize', 'hdrColor', 'hdrT'];
  const PRESETS = {
    def: ['Типовий', {}],
    min: ['Мінімальний', { style: 'lines', cardT: 1, panelT: 1, outline: 0.8, showHeader: false, showPlatform: false, font: 16, gap: 2 }],
    read: ['Читабельний над грою', { cardT: 0.08, cardColor: '#0c0c0c', outline: 0.9, font: 18, nameWeight: 600, textWeight: 500 }],
    big: ['Великий текст', { font: 24, emoteSize: 1.8, hdrSize: 16, textWeight: 500 }],
    twitch: ['Як у Twitch', { style: 'lines', nameMode: 'twitch', fontName: 'inter', fontText: 'inter', nameUpper: false, nameWeight: 700, showPlatform: false, cardT: 1, panelT: 0.15, panelColor: '#18181b', outline: 0.3 }],
  };
  const presetSel = el(`<select><option value="">${esc(t('Обрати…'))}</option>${Object.entries(PRESETS).map(([k, [n]]) => `<option value="${k}">${esc(t(n))}</option>`).join('')}</select>`);
  presetSel.onchange = () => {
    const p = PRESETS[presetSel.value];
    presetSel.value = '';
    if (!p || !confirm(t('Застосувати вигляд «{p}»? Зміняться сторінки «Вигляд»; канали, фільтри й звуки лишаться.', { p: t(p[0]) }))) return;
    for (const k of LOOK) s[k] = structuredClone(FC.DEF[k]);
    Object.assign(s, p[1]);
    FC.save(s);
    reload();
  };
  const sysFonts = el('<datalist id="sysfonts"></datalist>');
  fetch('/fonts').then((r) => r.json()).then((l) => sysFonts.replaceChildren(...l.map((f) => { const o = document.createElement('option'); o.value = f; return o; }))).catch(() => {});
  const ownFont = (k) => { const i = text(k, t('назва шрифту з Windows')); i.setAttribute('list', 'sysfonts'); return i; };
  const weightNote = () => el(`<div class="note">${esc(t('Свій шрифт: товщина спрацює, лише якщо в шрифті є таке накреслення. Якщо немає — Windows візьме найближче, і дві товщини можуть виглядати однаково.'))}</div>`);
  const timeOn = () => s.showTime, timeNote = 'час вимкнено';
  page('text', 'Текст', [
    sysFonts,
    row('Готовий вигляд', 'змінює всі сторінки «Вигляд» разом', presetSel),
    row('Вигляд повідомлень', '', select('style', [['cards', 'Картки'], ['lines', 'Компактні рядки']])),
    when(row('Велика літера ніку', 'кольоровий блок зліва', check('letter')), () => s.style !== 'lines', 'лише для карток'),
    row('Розмір тексту', '', range('font', 12, 30, 1, px)),
    row('Шрифт повідомлень', '', select('fontText', fonts)),
    showIf(row('Свій шрифт повідомлень', '', ownFont('fontTextOwn')), () => s.fontText === 'own'),
    row('Товщина повідомлень', '', select('textWeight', weights)),
    showIf(weightNote(), () => s.fontText === 'own'),
    row('Колір тексту', 'текст повідомлень', color('text')),
    row('Тінь під текстом', 'темна тінь навколо літер — текст читається на будь-якій грі, особливо без фону', range('outline', 0, 1, 0.05, pct)),
    row('Час повідомлення', '', check('showTime')),
    when(row('Формат часу', '', [select('timeFmt', [['24', '24 години'], ['12', '12 годин (AM/PM)']]), labelled(check('timeSec'), t('із секундами'))]), timeOn, timeNote),
  ]);

  // Palette: one colour per viewer, picked by a hash of the name, so a person keeps theirs.
  const palBox = el('<div class="pal"></div>');
  const drawPal = () => {
    if (!Array.isArray(s.palette) || !s.palette.length) s.palette = FC.DEF.palette.slice();
    const pal = s.palette;
    const chips = pal.map((c, i) => {
      const w = el(`<span class="chip"><input type="color" value="${esc(c)}"><button class="x" title="${esc(t('Прибрати'))}">✕</button></span>`);
      w.querySelector('input').oninput = (e) => { pal[i] = e.target.value; set('palette', pal); };
      w.querySelector('button').onclick = () => { if (pal.length > 1) { pal.splice(i, 1); set('palette', pal); drawPal(); } };
      return w;
    });
    palBox.replaceChildren(...chips, button('+', () => { pal.push(FC.genPalette(1)[0]); set('palette', pal); drawPal(); }, 'add'));
  };
  drawPal();
  const presets = el(`<select><option value="">${esc(t('Обрати…'))}</option>${Object.entries(FC.PALETTES).map(([k, [n, c]]) => `<option value="${k}">${esc(t(n))} · ${c.length}</option>`).join('')}</select>`);
  presets.onchange = () => { const p = FC.PALETTES[presets.value]; if (p) { set('palette', p[1].slice()); drawPal(); } presets.value = ''; };
  uses('palette');
  const palOn = () => s.nameMode !== 'mono', palNote = 'не діє в режимі «Один колір»';
  page('names', 'Ніки', [
    row('Кольори ніків', 'як у Twitch — колір, який людина обрала собі в Twitch; хто не обрав, і YouTube — з палітри', select('nameMode', [['brand', 'Палітра'], ['twitch', 'Як у Twitch'], ['mono', 'Один колір (підсвічування)']])),
    when(row('Палітра', 'кожна людина отримує один колір із палітри й зберігає його; клацни колір, щоб змінити', palBox), palOn, palNote),
    when(row('Готові палітри', '', presets), palOn, palNote),
    when(row('Згенерувати палітру', 'кольори однакової яскравості, що пасують одне одному й читаються на темному', [...range('palGen', 2, 12, 1, (v) => t('{n} кольорів', { n: v })), button('Згенерувати', () => { set('palette', FC.genPalette(s.palGen)); drawPal(); })]), palOn, palNote),
    when(row('Світліші кольори Twitch', 'темні кольори ніків світлішають, щоб читатися на темному', check('readable')), () => s.nameMode === 'twitch', 'лише для «Як у Twitch»'),
    row('Шрифт ніків', '', select('fontName', fonts)),
    showIf(row('Свій шрифт ніків', '', ownFont('fontNameOwn')), () => s.fontName === 'own'),
    row('Товщина ніків', '', select('nameWeight', weights)),
    showIf(weightNote(), () => s.fontName === 'own'),
    row('Ніки великими літерами', '', check('nameUpper')),
    row('Займенники', 'she/her, he/him біля ніку — якщо людина вказала їх на pronouns.alejo.io; лише Twitch', check('pronouns')),
  ]);

  page('emotes', 'Емоути й значки', [
    row('Емоути', 'емоути каналу й загальні з цих сервісів', [labelled(check('e7tv'), '7TV'), labelled(check('eBttv'), 'BTTV'), labelled(check('eFfz'), 'FFZ')]),
    row('Розмір емоутів', 'відносно розміру тексту', range('emoteSize', 1, 3, 0.1, (v) => v.toFixed(1) + '×')),
    row('Значок платформи', 'Twitch / YouTube біля ніку', check('showPlatform')),
    row('Значки ролей', 'стрімер, мод, VIP, спонсор, «вперше»', check('showBadges')),
    when(row('Стиль значків', 'картинками — як на Twitch (і значок спонсора YouTube); де картинок немає, лишаються слова', select('badgeStyle', [['img', 'Картинками'], ['text', 'Словами']])), () => s.showBadges, 'значки ролей вимкнено'),
    when(row('Фарби й значки 7TV', 'кольорові ніки й значки, які люди обрали собі в 7TV; значки — коли ввімкнено значки ролей', check('stv')), () => s.e7tv, 'діє, коли ввімкнено емоути 7TV'),
  ]);

  page('background', 'Фон', [
    row('Колір повідомлень', '', color('cardColor')),
    row('Прозорість повідомлень', '100% — фону під повідомленнями немає, видно лише текст', range('cardT', 0, 1, 0.02, pct)),
    row('Колір фону вікна', 'фон усього вікна за повідомленнями', color('panelColor')),
    row('Прозорість фону вікна', '100% — вікна не видно зовсім', range('panelT', 0, 1, 0.02, pct)),
    row('Заокруглення повідомлень', '', range('cardRadius', 0, 18, 1, px)),
    row('Відстань між повідомленнями', '', range('gap', 0, 20, 1, px)),
  ]);

  const hdrOn = () => s.showHeader, hdrNote = 'верхній рядок вимкнено';
  page('header', 'Верхній рядок', [
    row('Показувати верхній рядок', 'стан каналів, глядачі, час', check('showHeader')),
    when(row('Що показувати', 'кількість глядачів і час стріму — лише для Twitch', [labelled(check('hdrTw'), t('Стан Twitch')), labelled(check('hdrYt'), t('Стан YouTube')), ...(FC.KICK ? [labelled(check('hdrKk'), t('Стан Kick'))] : []), labelled(check('hdrViewers'), t('Кількість глядачів')), labelled(check('hdrUptime'), t('Скільки йде стрім')), labelled(check('hdrClock'), t('Годинник'))]), hdrOn, hdrNote),
    when(row('Розмір тексту', '', range('hdrSize', 10, 22, 1, px)), hdrOn, hdrNote),
    when(row('Колір тексту', '', color('hdrColor')), hdrOn, hdrNote),
    when(row('Прозорість фону', 'темна смуга під рядком; 100% — без неї', range('hdrT', 0, 1, 0.05, pct)), hdrOn, hdrNote),
  ]);

  // ===== App ============================================================
  group('Програма');

  const lockBtn = button('', () => FC.host('lock').then(refresh));
  const showBtn = button('', () => FC.host('show').then(refresh));
  const perGame = el('<input type="checkbox">');
  perGame.onchange = () => FC.host('pergame', perGame.checked ? 1 : 0).then(refresh);
  const noCap = el('<input type="checkbox">');
  noCap.onchange = () => FC.host('nocap', noCap.checked ? 1 : 0).then(refresh);
  const games = el('<div class="ctl"></div>');
  let gamesKey = '', monKey = '';
  const monSel = el('<select></select>');
  monSel.onchange = () => FC.host('monitor', monSel.value).then(refresh);
  const monRow = row('Монітор', 'чат переїде на обраний монітор, на те саме місце', monSel);
  const gamesRow = row('Запам’ятані ігри', '', games);
  page('window', 'Вікно', [
    el(`<div class="note">${esc(t('Гра має бути у вікні без рамок (borderless): у повноекранному режимі вона перекриває будь-які вікна, і чат не видно.'))}</div>`),
    row('Закріпити чат', 'закріплений чат пропускає клацання в гру; щоб посунути, змінити розмір чи прогорнути історію коліщатком — відкріпи', lockBtn),
    row('Показати чат', '', showBtn),
    row('Ховати від захоплення екрана', 'OBS, Discord і програми запису не бачать вікно чату — навіть із захопленням усього екрана', noCap),
    row('Своє місце для кожної гри', 'у грі на весь екран відкріпи й посунь чат — наступного разу в цій грі він стане туди сам; поза іграми — звичайне місце', perGame),
    gamesRow,
    monRow,
    row('Повернути вікно чату на місце', 'якщо воно загубилося за екраном', button('Повернути', () => FC.host('resetpos'))),
  ]);

  // The chat for OBS: browser sources (/obs, /obs?featured, /obs?alerts — they read the settings file and follow its
  // changes), the dock (/dock) and the local API for other apps.
  const base = `127.0.0.1:${location.port || 8792}`;
  const address = (url) => {
    const box = el(`<input type="text" class="url" readonly value="${esc(url)}">`);
    box.onclick = () => box.select();
    const copied = el('<span class="val"></span>');
    const copy = button('Копіювати', async () => {
      try { await navigator.clipboard.writeText(url); } catch { box.select(); document.execCommand('copy'); }
      copied.textContent = t('скопійовано');
      setTimeout(() => { copied.textContent = ''; }, 2000);
    });
    return [box, copy, copied];
  };
  // Values of the OBS source alone (obsOwn): kept in s.obs, the overlay's value until changed.
  const obsVal = (k) => (k in s.obs ? s.obs[k] : s[k]);
  const obsSet = (k, v) => { s.obs = { ...s.obs, [k]: v }; set('obs', s.obs); };
  const orange = (k, min, max, step, fmt = (v) => v) => {
    const i = el(`<input type="range" min="${min}" max="${max}" step="${step}" value="${obsVal(k)}">`), v = el(`<span class="val">${fmt(obsVal(k))}</span>`);
    i.oninput = () => { obsSet(k, +i.value); v.textContent = fmt(+i.value); };
    return [i, v];
  };
  const ocheck = (k) => { const i = el('<input type="checkbox">'); i.checked = !!obsVal(k); i.onchange = () => obsSet(k, i.checked); return i; };
  uses('obs');
  const obsOwnOn = () => s.obsOwn;
  const obsOnly = el('<input type="checkbox">');
  obsOnly.onchange = () => FC.host('obsonly', obsOnly.checked ? 1 : 0).then(refresh);
  page('obs', 'OBS', [
    row('Чат як джерело OBS', 'в OBS: Джерела → + → Браузер, встав цю адресу; ширина й висота — на свій смак, наприклад 420 × 620', address(`http://${base}/obs`)),
    el(`<div class="note">${esc(t('Джерело показує той самий чат: канали й зміни налаштувань підхоплює одразу. Звуків і підказок у ньому немає, а програма має бути відкрита. Чат поверх гри працює як і раніше: можна лишити обидва або сховати вікно.'))}</div>`),
    row('Свої значення для джерела', 'інакше джерело бере ті самі, що й чат поверх гри', check('obsOwn')),
    showIf(row('Верхній рядок', '', ocheck('showHeader')), obsOwnOn),
    showIf(row('Скільки показувати', '', orange('maxMsgs', 3, 40, 1)), obsOwnOn),
    showIf(row('Зникати через', '', orange('fade', 0, 120, 5, (v) => (v ? sec(v) : t('ніколи')))), obsOwnOn),
    showIf(row('Ховати чат, коли тихо', '', orange('idleHide', 0, 300, 5, (v) => (v ? sec(v) : t('ніколи')))), obsOwnOn),
    showIf(row('Затримка показу', '', orange('delay', 0, 10, 1, (v) => (v ? sec(v) : t('без затримки')))), obsOwnOn),
    showIf(row('Розмір тексту', '', orange('font', 12, 30, 1, px)), obsOwnOn),
    showIf(row('Прозорість повідомлень', '', orange('cardT', 0, 1, 0.02, pct)), obsOwnOn),
    showIf(row('Прозорість фону вікна', '', orange('panelT', 0, 1, 0.02, pct)), obsOwnOn),
    showIf(row('Нові зверху', '', ocheck('newestTop')), obsOwnOn),
    showIf(row('Час повідомлення', '', ocheck('showTime')), obsOwnOn),
    row('Разом з OBS', 'чат поверх гри з’являється, коли відкривається OBS, і ховається, коли OBS закрито; вмикає й запуск з Windows', obsOnly),
    row('Док для OBS', 'в OBS: Docks → Custom Browser Docks, встав цю адресу; там уся історія чату, а клац по повідомленню виводить його на стрім', address(`http://${base}/dock`)),
    row('Обране повідомлення', 'окреме джерело «Браузер» для повідомлення, обраного в доці: картка як у чаті, лише більша; наприклад 800 × 300', address(`http://${base}/obs?featured`)),
    row('Скільки показувати обране', '', range('featSec', 0, 60, 1, (v) => (v ? sec(v) : t('доки не прибереш')))),
    row('Розмір обраного', 'відносно розміру тексту чату', range('featScale', 1, 2.5, 0.1, (v) => v.toFixed(1) + '×')),
    row('Сповіщення', 'ще одне джерело «Браузер»: підписки, спонсорство, рейди, біти, суперчати по одному, зі звуком події; наприклад 800 × 300', address(`http://${base}/obs?alerts`)),
    row('Стиль сповіщень', '', select('alertStyle', [['card', 'Картка по центру'], ['bar', 'Смуга згори']])),
    row('Скільки показувати сповіщення', '', range('alertSec', 3, 20, 1, sec)),
    row('Розмір сповіщень', 'відносно розміру тексту чату', range('alertScale', 1, 2.5, 0.1, (v) => v.toFixed(1) + '×')),
    row('Передавати YouTube у сцени', 'для своїх сцен OBS, що слухають адресу /events: вони отримуватимуть і YouTube-чат', check('relay')),
    row('API для інших програм', 'усі повідомлення й події як JSON: WebSocket або SSE /api/events (Streamer.bot, Stream Deck, свої скрипти)', [...address(`ws://${base}/api/ws`), button('Опис', () => FC.host('open', 'api'))]),
  ]);

  const hkBtns = [];
  const hkRow = (i, label, hint = '') => {
    const b = el('<button class="hk"></button>');
    b.onclick = () => {
      b.classList.add('rec'); b.textContent = t('натисни поєднання…');
      const on = (e) => {
        e.preventDefault();
        if (['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return;
        removeEventListener('keydown', on, true);
        b.classList.remove('rec');
        if (e.key === 'Escape') { refresh(); return; }
        const k = /^F\d+$/.test(e.key) ? e.key : e.code.replace(/^Key|^Digit/, '');
        const combo = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && 'Win', k].filter(Boolean).join('+');
        FC.host('hk', combo, '&id=' + i).then(refresh);
      };
      addEventListener('keydown', on, true);
    };
    const busy = el('<span class="warn"></span>');
    hkBtns[i] = [b, busy];
    return row(label, hint, [b, button('✕', () => FC.host('hk', '-', '&id=' + i).then(refresh), 'clear'), busy]);
  };
  page('keys', 'Клавіші', [
    hkRow(0, 'Показати / сховати чат'),
    hkRow(1, 'Закріпити / відкріпити'),
    hkRow(2, 'Відкрити налаштування'),
    hkRow(3, 'Підглянути чат', 'останні повідомлення на 6 с — навіть зниклі чи сховані, коли тихо'),
    hkRow(4, 'Вимкнути / увімкнути звуки', 'усі звуки й озвучення'),
    hkRow(5, 'Очистити чат', 'лише на екрані; док і API лишаються'),
    hkRow(6, 'Прибрати обране', 'знімає обране повідомлення з джерела OBS'),
    hkRow(7, 'Перервати озвучення', 'замовкнути й забути чергу'),
    el(`<div class="note">${esc(t('Якщо поєднання вже має інша дія, вони міняються місцями. ✕ — без клавіші.'))}</div>`),
  ], () => FC.host('hkreset'));

  const langSel = el(`<select>${FC.LANGS.map(([v, n]) => `<option value="${v}" ${s.lang === v ? 'selected' : ''}>${esc(v === 'auto' ? t(n) : n)}</option>`).join('')}</select>`);
  langSel.onchange = () => { set('lang', langSel.value); FC.s = s; FC.host('lang', FC.lang()).then(reload); };
  const autostart = el('<input type="checkbox">');
  autostart.onchange = () => FC.host('autostart', autostart.checked ? 1 : 0).then(refresh);
  // Settings to a file and back: only keys the app knows are taken from a file.
  const importFile = el('<input type="file" accept=".json,application/json" style="display:none">');
  importFile.onchange = () => {
    const f = importFile.files[0];
    if (!f) return;
    f.text().then((txt) => {
      let d;
      try { d = JSON.parse(txt); } catch { d = null; }
      if (!d || typeof d !== 'object' || Array.isArray(d)) { alert(t('Це не файл налаштувань Foldback Chat.')); return; }
      const picked = Object.fromEntries(Object.entries(d).filter(([k]) => k in FC.DEF));
      if (!Object.keys(picked).length) { alert(t('Це не файл налаштувань Foldback Chat.')); return; }
      if (!confirm(t('Замінити налаштування тими, що у файлі?'))) return;
      FC.save({ ...s, ...picked });
      reload();
    });
  };
  const exportSettings = () => {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([JSON.stringify(s, null, 2)], { type: 'application/json' }));
    a.download = 'foldback-chat-settings.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 5000);
  };
  const exit = el('<div class="actions"></div>');
  exit.append(
    button('Скинути все', () => {
      if (!confirm(t('Скинути всі налаштування до типових? Канали, кольори, звуки й клавіші стануть як після встановлення; місце вікна й ігри лишаться.'))) return;
      FC.save({});
      FC.host('hkreset').then(reload);
    }),
    button('Вийти', () => FC.host('quit'), 'danger'),
  );
  // Window theme: a chip per theme (its background with the accent), own colours for «custom».
  const themeBox = el('<div class="themes"></div>');
  const drawThemes = () => themeBox.replaceChildren(...Object.entries(FC.THEMES).map(([k, [name]]) => {
    const c = FC.themeColors(k, k === 'win' ? { ...win, light: false } : win);
    const b = el(`<button data-k="${k}"><span class="sw"><i></i></span>${esc(t(name))}</button>`);
    // «Same as Windows» shows both of its modes: light and dark halves.
    b.querySelector('.sw').style.background = k === 'win' ? 'linear-gradient(135deg, #f3f3f3 50%, #202020 50%)' : c.bg;
    b.querySelector('.sw i').style.background = c.hi;
    b.onclick = () => set('uiTheme', k);
    return b;
  }));
  uses('uiTheme', 'uiBg', 'uiAccent');
  page('general', 'Загальне', [
    row('Тема вікна', 'вікно налаштувань, меню в треї й док OBS; сам чат має свої кольори — на сторінках «Вигляд»', themeBox),
    showIf(row('Фон теми', '', color('uiBg')), () => s.uiTheme === 'custom'),
    showIf(row('Акцент теми', 'перемикачі, повзунки, обране', color('uiAccent')), () => s.uiTheme === 'custom'),
    row('Мова', '', langSel),
    row('Запускати з Windows', '', autostart),
    row('Налаштування у файлі', 'зберегти всі налаштування у файл або взяти з файлу — для резервної копії чи іншого ПК; свої звуки не входять', [button('Зберегти у файл', exportSettings), button('Взяти з файлу…', () => importFile.click()), importFile]),
    exit,
  ]);

  const version = el('<span class="val"></span>');
  const updState = el('<span class="upd"></span>');
  const checkUpdate = async () => {
    updState.textContent = t('Перевіряю…');
    let r = {};
    try { r = await fetch('/update').then((x) => x.json()); } catch { /* host unavailable */ }
    updState.replaceChildren(t({ new: 'Є нова версія {v}', latest: 'У тебе найновіша версія', none: 'Релізів на GitHub ще немає' }[r.status] || 'Не вдалося перевірити: немає зв’язку', { v: r.latest || '' }));
    if (r.status === 'new') updState.appendChild(button('Завантажити', () => FC.host('open', 'releases')));
  };
  const head = el(`<div class="about"><img src="icon.png" alt=""><div><b>Foldback Chat</b></div></div>`);
  head.querySelector('div').appendChild(version);
  page('about', 'Про програму', [
    head,
    row('Автор', '', el('<span>Fenderenko</span>')),
    row('GitHub', 'github.com/Fenderenko/FoldbackChat', button('Відкрити', () => FC.host('open', 'repo'))),
    row('Оновлення', '', [button('Перевірити', checkUpdate), updState]),
  ]);

  // The overlay window hears the storage event, the OBS source the host's /events.
  const test = (m) => {
    const v = JSON.stringify({ ...m, n: Date.now() });
    localStorage.setItem('fc.test', v);
    fetch('/push?e=test', { method: 'POST', body: v }).catch(() => {});
  };
  page('test', 'Перевірка', [
    row('Повідомлення чату', 'з’являться в чаті поверх гри, у джерелі OBS і доці, події — і в сповіщеннях; ніки мають кольори Twitch — видно різницю між режимами кольорів', [
      button('Повідомлення', () => test({ name: 'Lyalka', color: '#FF69B4', text: t('привіт! як полювання?') }), '', '✉\uFE0E'),
      button('Новачок', () => test({ name: 'Novachok', color: '#1E90FF', text: t('я тут уперше'), first: true }), '', '✧'),
      button('Згадка', () => test({ name: 'Kozak_77', color: '#9ACD32', text: t('{name}, глянь чат', { name: (s.mentions.split(',')[0] || s.twitch || 'Foldback').trim() }) }), '', '@'),
      button('Модератор', () => test({ name: 'Varta', color: '#00C8AF', text: t('без спаму, будь ласка'), badges: { mod: true } }), '', '⚡\uFE0E'),
      button('Відповідь', () => test({ name: 'Orest', color: '#FF4500', text: t('згоден, гарний був постріл'), reply: { name: 'Lyalka', text: t('привіт! як полювання?') } }), '', '↩\uFE0E'),
    ]),
    row('Події каналу', '', [
      button('Відстежування', () => test({ kind: 'follow', name: 'rybolov', color: '#69db7c', text: '', amount: t('нове відстежування') }), '', '♥\uFE0E'),
      button('Рейд', () => test({ kind: 'raid', name: 'karpat_raid', text: '', amount: t('рейд · {n} глядачів', { n: 27 }) }), '', '➤'),
    ]),
    row('Гроші', '', [
      button('Підписка', () => test({ kind: 'sub', name: 'huntress_ua', color: '#DAA520', text: t('тримай!'), amount: t('підписка · {n} міс.', { n: 7 }) }), '', '★'),
      button('Донат', () => test({ platform: 'don', kind: 'donation', name: 'taras_s', text: t('тримай!'), amount: '500 ₴' }), '', '₴'),
      button('Бали каналу', () => test({ name: 'Myroslava', color: '#8A2BE2', text: t('виділене за бали'), highlighted: true }), '', '●'),
      button('Нагорода', () => test({ name: 'Kozak_77', color: '#9ACD32', text: t('зіграй на снайперці'), reward: true }), '', '⚑'),
    ]),
    row('YouTube', '', [
      button('YouTube', () => test({ platform: 'yt', name: 'dzyga', text: t('дивлюсь з ютуба') }), '', '▶\uFE0E'),
      button('Суперчат', () => test({ platform: 'yt', kind: 'superchat', name: 'Vovk', text: t('на патрони'), amount: '100 ₴' }), '', '◆'),
    ]),
  ]);

  syncDeps();
  theme();
  let first = 'channels';
  try { first = localStorage.getItem('fc.page') || first; } catch { /* storage unavailable */ }
  show(pages.some(([id]) => id === first) ? first : 'channels');

  async function refresh() {
    const st = await FC.state();
    const w = { accent: st.accent, light: !!st.light };
    if (JSON.stringify(w) !== JSON.stringify(win)) { win = w; theme(); }
    lockBtn.textContent = t(st.locked ? 'Закріплено — відкріпити' : 'Відкріплено — закріпити');
    showBtn.textContent = t(st.shown ? 'Видно — сховати' : 'Сховано — показати');
    autostart.checked = !!st.autostart;
    obsOnly.checked = !!st.obsonly;
    version.textContent = st.version ? t('версія {v}', { v: st.version }) : '';
    noCap.checked = !!st.nocap;
    gamesRow.hidden = !st.pergame;
    (st.hk || []).forEach((v, i) => {
      if (!hkBtns[i] || hkBtns[i][0].classList.contains('rec')) return;
      hkBtns[i][0].textContent = !v || v === '-' ? t('немає') : v;
      hkBtns[i][1].textContent = st.hkbusy?.[i] ? t('зайнято іншою програмою — обери інше') : '';
    });
    perGame.checked = !!st.pergame;
    const mk = JSON.stringify([st.monitors, st.monitor]);
    if (mk !== monKey) {
      monKey = mk;
      const mons = st.monitors || [];
      monRow.hidden = mons.length < 2;
      monSel.replaceChildren(...mons.map((m, i) => {
        const o = document.createElement('option');
        o.value = i;
        o.textContent = t('Монітор {n}', { n: i + 1 }) + ` · ${m.w}×${m.h}` + (m.primary ? ' · ' + t('основний') : '');
        o.selected = i === st.monitor;
        return o;
      }));
    }
    const key = JSON.stringify([st.games, st.game]);
    if (key !== gamesKey) {
      gamesKey = key;
      const items = (st.games || []).map((g) => { const x = el(`<span class="game">${esc(g)}${g === st.game ? ' · ' + esc(t('зараз')) : ''}</span>`); x.appendChild(button('Забути', () => FC.host('forget', g).then(refresh))); return x; });
      games.replaceChildren(...(items.length ? items : [el(`<span class="val">${esc(t('ще жодної'))}</span>`)]));
    }
  }
  refresh();
  setInterval(refresh, 3000);
})();
