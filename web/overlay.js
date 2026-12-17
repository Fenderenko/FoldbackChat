// Overlay window: renders the merged chat, plays sounds, relays YouTube to the OBS scenes.
// Messages are kept in a short history and the list is rebuilt from it on every settings change, so
// options apply to messages already on screen and a larger "how many" brings hidden ones back.
// At /obs the same page is an OBS browser source: always locked, silent, no relay; settings and test
// messages come from the host over /events. /obs?featured shows only the featured message, /obs?alerts the events
// (subs, raids, bits, Super Chats) one at a time with their sound — both from /api/events.
// The in-app window is the source of the local API: every message, deletion and state goes to /api/push.
(() => {
  const list = document.getElementById('list'), head = document.getElementById('head'), hint = document.getElementById('hint'), more = document.getElementById('more');
  const params = new URLSearchParams(location.search);
  const OBS = location.pathname === '/obs' || params.has('obs');
  const FEAT = OBS && params.has('featured'), ALERTS = OBS && params.has('alerts');
  document.body.classList.toggle('obs', OBS);
  document.body.classList.toggle('feat', FEAT || ALERTS);
  document.body.classList.toggle('alerts', ALERTS);
  const ICON = {
    tw: '<svg class="pf" viewBox="0 0 24 24"><path fill="#a970ff" d="M4 3 3 7v12h4v3h3l3-3h4l5-5V3H4Zm16 10-3 3h-4l-3 3v-3H6V5h14v8Z"/><path fill="#a970ff" d="M15 7h2v5h-2zM10 7h2v5h-2z"/></svg>',
    yt: '<svg class="pf" viewBox="0 0 24 24"><rect x="1.5" y="5" width="21" height="14" rx="4" fill="#ff3d3d"/><path fill="#fff" d="m10 9 5.2 3-5.2 3z"/></svg>',
    kk: '<svg class="pf" viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" rx="5" fill="#53fc18"/><path fill="#0b0b0b" d="M7.5 6h3v4.2L13.8 6h3.6l-4 5.4 4.2 6.6h-3.7l-2.8-4.6-.6.8V18h-3z"/></svg>',
    // A Donatello donation.
    don: '<svg class="pf" viewBox="0 0 24 24"><path fill="#57d364" d="M12 21 3.5 12.8C1 10.3 1.7 6.2 4.8 4.9 6.9 4 9.4 4.7 11 6.5l1 1.1 1-1.1c1.6-1.8 4.1-2.5 6.2-1.6 3.1 1.3 3.8 5.4 1.3 7.9z"/></svg>',
    // Channel points reward.
    pts: '<svg class="pf" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="2.4"/><path d="M12 8a4 4 0 0 1 4 4" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/></svg>',
  };
  const HIST_MAX = 200;
  let hist = [];
  // History scroll: how many of the newest messages are skipped (0 = live). Only while unlocked.
  let back = 0;
  let lastPing = 0;
  const host = { locked: true, hk: [] };
  // Peek (a hotkey): the last messages show for a few seconds even when faded out or hidden when quiet.
  let peekUntil = 0;
  const peeking = () => Date.now() < peekUntil;
  // Mentions that came while the chat window was hidden (the tray tip counts them).
  let missed = 0;

  function apply() {
    const s = FC.s, b = document.body.style;
    // "own" is any font installed in Windows, by name; quotes and backslashes are dropped so the name can't break the CSS.
    const font = (k, own) => `'${k === 'own' ? String(own || 'Segoe UI').replace(/['"\\;]/g, '') : (FC.FONTS[k] || FC.FONTS.plex)[0]}', 'Segoe UI', sans-serif`;
    b.setProperty('--fs', s.font + 'px');
    b.setProperty('--card', 1 - s.cardT);
    b.setProperty('--cardc', s.cardColor);
    b.setProperty('--panel', 1 - s.panelT);
    b.setProperty('--panelc', s.panelColor);
    b.setProperty('--radius', s.cardRadius + 'px');
    b.setProperty('--gap', s.gap + 'px');
    b.setProperty('--tq', s.accent);
    b.setProperty('--fg', s.text);
    b.setProperty('--emo', s.emoteSize + 'em');
    b.setProperty('--fname', font(s.fontName, s.fontNameOwn));
    b.setProperty('--ftext', font(s.fontText, s.fontTextOwn));
    b.setProperty('--wname', s.nameWeight);
    b.setProperty('--wtext', s.textWeight);
    b.setProperty('--ol', s.outline);
    b.setProperty('--hfs', s.hdrSize + 'px');
    b.setProperty('--hc', s.hdrColor);
    b.setProperty('--hbg', 1 - s.hdrT);
    b.setProperty('--fscale', ALERTS ? s.alertScale : s.featScale);
    document.body.classList.toggle('lines', s.style === 'lines');
    document.body.classList.toggle('noletter', !s.letter);
    document.body.classList.toggle('upper', !!s.nameUpper);
    document.body.classList.toggle('top', s.newestTop);
    document.body.classList.toggle('al-bar', s.alertStyle === 'bar');
    for (const k of ['ring', 'glow', 'bar', 'tint']) document.body.classList.toggle('hl-' + k, (s.hlStyle || 'ring') === k);
    head.style.display = s.showHeader ? '' : 'none';
    renderAll();
    drawHead();
  }

  function build(m) {
    const s = FC.s;
    const el = document.createElement('div');
    const ev = m.kind !== 'chat';
    el.className = 'msg' + (m.mention ? ' mention' : '') + (m.first && s.hlFirst ? ' first' : '') + (ev && s.hlEvents ? ' event' : '') + (m.own ? ' own' : '') + (m.highlighted && s.hlPoints ? ' hl' : '')
      + (!ev && s.hlMods && m.badges?.mod && !m.mention && !(m.first && s.hlFirst) ? ' modhl' : '');
    el.dataset.id = m.id || '';
    el.dataset.login = (m.login || '').toLowerCase();
    const col = ev ? (m.kind === 'raid' ? 'var(--ac)' : m.kind === 'follow' ? '#69db7c' : m.kind === 'donation' || m.platform === 'yt' ? '#ffcf5a' : 'var(--lav)') : m.own ? '#f2f2f2' : FC.color(m);
    el.style.setProperty('--c', col);
    const L = document.createElement('div'); L.className = 'L'; L.textContent = FC.initial(m.name);
    const b = document.createElement('div'); b.className = 'b';
    const top = document.createElement('div'); top.className = 'top';
    // The platform mark is always the first element of the line, so toggling it never shifts the rest.
    if (s.showPlatform) top.insertAdjacentHTML('beforeend', ICON[m.platform] || '');
    // Badge pictures (as on Twitch) go before the name; platforms without pictures keep the words.
    const imgs = s.showBadges && s.badgeStyle === 'img' ? FC.badgeImgs(m) : [];
    for (const b of imgs) { const i = document.createElement('img'); i.className = 'bi'; i.src = b.src; i.alt = i.title = b.title; top.appendChild(i); }
    const nm = document.createElement('span'); nm.className = 'nm'; nm.textContent = m.name; top.appendChild(nm);
    if (m.reward && s.hlPoints) top.insertAdjacentHTML('beforeend', ICON.pts);
    const tag = (txt, cls = 'bd') => { const x = document.createElement('span'); x.className = cls; x.textContent = txt; top.appendChild(x); return x; };
    const mark = FC.person(m)?.mark;
    if (mark) tag(mark);
    if (s.showBadges) {
      const bd = m.badges || {}, pics = imgs.length > 0;
      const tags = [!pics && bd.owner && 'стрімер', !pics && bd.mod && 'мод', !pics && bd.vip && 'vip', !pics && bd.member && 'спонсор', m.first && 'вперше'].filter(Boolean);
      for (const t of tags) tag(FC.t(t));
    }
    // Twitch Shared Chat: the channel the message came from.
    if (m.shared && s.shared === 'mark') { const x = tag('↗', 'bd sh'); FC.roomName(m.shared).then((n) => { if (n) x.textContent = '↗ ' + n; }); }
    // Pronouns, once known (Twitch only, opt-in).
    if (s.pronouns && m.platform === 'tw' && m.kind === 'chat' && m.login) FC.pronoun(m.login).then((pr) => { if (pr) { const x = document.createElement('span'); x.className = 'pr'; x.textContent = pr; nm.after(x); } });
    if (m.count > 1) tag('×' + m.count, 'rep');
    // 7TV: the person's paint on the name and their 7TV badge after it, once known (cached after the first look-up).
    if (s.stv && s.e7tv && m.kind === 'chat' && !m.own) {
      FC.stv(m).then(({ paint, badge }) => {
        if (paint) { nm.classList.add('painted'); nm.style.backgroundImage = paint.image; nm.style.filter = paint.filter; nm.classList.toggle('pimg', paint.url); }
        if (badge && s.showBadges) { const i = document.createElement('img'); i.className = 'bi'; i.src = badge.src; i.alt = i.title = badge.title; nm.after(i); }
      });
    }
    if (s.showTime) tag(FC.time(new Date(m.at)), 't');
    b.appendChild(top);
    if (m.reply && s.showReplies) { const r = document.createElement('div'); r.className = 'rp'; r.textContent = `↪ ${m.reply.name}: ${m.reply.text}`; b.appendChild(r); }
    if (m.amount) { const a = document.createElement('div'); a.className = 'am'; a.textContent = m.amount; b.appendChild(a); }
    if (m.parts && m.parts.length && (m.text || '').trim()) {
      const x = document.createElement('div'); x.className = 'x';
      for (const p of m.parts) {
        if (p.img) { const i = document.createElement('img'); i.src = p.img; i.alt = p.alt || ''; x.appendChild(i); } else x.appendChild(document.createTextNode(p.t));
      }
      b.appendChild(x);
    }
    el.append(L, b);
    return el;
  }

  // Messages that are still due on screen: the newest maxMsgs, minus those whose fade time has passed.
  // While scrolled back, faded messages count too: that is the point of looking back.
  function visible() {
    const s = FC.s, now = Date.now(), n = Math.max(1, s.maxMsgs | 0);
    if (back > 0) return hist.slice(0, hist.length - back).slice(-n);
    if (peeking()) return hist.slice(-n);
    return hist.filter((m) => !(s.fade > 0 && now - m.at > s.fade * 1000)).slice(-n);
  }

  // Before the first message: what to do when no channel is set, or that the chat is connected and waiting.
  // The waiting line stays out of the OBS source, viewers don't need it.
  function placeholder() {
    const s = FC.s, hk = host.hk?.[2];
    let txt = '';
    // The OBS source stays empty: viewers don't need the app's hints.
    if (OBS) return [];
    if (!(s.twitchOn && s.twitch) && !(s.ytOn && s.youtube) && !(s.kickOn && s.kick)) txt = hk && hk !== '-' ? FC.t('Вкажи канал у налаштуваннях ({hk})', { hk }) : FC.t('Вкажи канал у налаштуваннях Foldback Chat');
    else if (!OBS && (FC.status.tw === 'live' || FC.status.yt === 'live' || FC.status.kk === 'live')) txt = FC.t('Підключено · чекаємо на повідомлення');
    if (!txt) return [];
    const el = document.createElement('div');
    el.className = 'ph';
    el.textContent = txt;
    return [el];
  }

  function renderAll() {
    if (FEAT) { list.replaceChildren(...(featured ? [build(FC.fromApi(featured))] : [])); return; }
    if (ALERTS) return;
    const items = visible().map((m) => { const el = build(m); el.style.animation = 'none'; fadeLater(el, m); return el; });
    if (FC.s.newestTop) items.reverse();
    list.replaceChildren(...(hist.length ? items : placeholder()));
    more.textContent = back > 0 ? `${FC.s.newestTop ? '↑' : '↓'} ${back}` : '';
    document.body.classList.toggle('back', back > 0);
  }

  // Mouse wheel from the host (unlocked window only): up = older messages; reversed when the newest are on top.
  window.fcWheel = (delta) => {
    if (host.locked || !delta) return;
    const older = (delta > 0) !== !!FC.s.newestTop;
    const max = Math.max(0, hist.length - 1);
    back = Math.min(max, Math.max(0, back + (older ? 3 : -3)));
    renderAll();
  };

  function add(m) {
    hist.push(m);
    if (hist.length > HIST_MAX) hist = hist.slice(-HIST_MAX);
    wake();
    if (hist.length === 1) list.replaceChildren();
    // Looking back: the view stays put, the counter of newer messages grows.
    if (back > 0) { back = Math.min(back + 1, hist.length - 1); more.textContent = `${FC.s.newestTop ? '↑' : '↓'} ${back}`; return; }
    const s = FC.s, el = build(m);
    if (s.newestTop) list.prepend(el); else list.appendChild(el);
    while (list.children.length > Math.max(1, s.maxMsgs | 0)) (s.newestTop ? list.lastChild : list.firstChild).remove();
    fadeLater(el, m);
  }

  // "Fade after": each line leaves fade seconds after it came — also a line drawn again by a full rebuild (a timeout,
  // a settings change), which gets the time it has left.
  function fadeLater(el, m) {
    const s = FC.s;
    if (!(s.fade > 0) || back > 0 || peeking()) return;
    setTimeout(() => { el.classList.add('gone'); setTimeout(() => el.remove(), 900); }, Math.max(0, s.fade * 1000 - (Date.now() - m.at)));
  }

  // "Hide when quiet": the whole chat shows for idleHide seconds after a message or a settings change.
  let idleTimer = 0;
  function wake() {
    if (FEAT || ALERTS) return;
    clearTimeout(idleTimer);
    document.body.classList.remove('idle');
    if (FC.s.idleHide > 0) idleTimer = setTimeout(() => document.body.classList.add('idle'), FC.s.idleHide * 1000);
  }

  function sound(m) {
    const s = FC.s;
    if (OBS || m.history || (m.own && s.quietOwn)) return;
    if (m.kind !== 'chat') return FC.play('event');
    if (m.mention) return FC.play('mention');
    if (m.first) return FC.play('first');
    if (Date.now() - lastPing < s.cooldown * 1000) return;
    lastPing = Date.now();
    FC.play('msg');
  }

  // Reading aloud (Windows voices through the page), only in the app's own window and only the chosen messages.
  function speak(m) {
    const s = FC.s;
    if (OBS || !s.tts || s.mute || m.history || m.own || !window.speechSynthesis) return;
    const ev = m.kind !== 'chat';
    if (!((s.ttsAll && !ev) || (s.ttsMentions && m.mention) || (s.ttsFirst && m.first) || (s.ttsEvents && ev) || (s.ttsPeople && FC.person(m)))) return;
    let txt = (m.parts || []).filter((p) => !p.img).map((p) => p.t).join('').replace(/https?:\/\/\S+|www\.\S+/gi, '').replace(/\s+/g, ' ').trim();
    if (ev) txt = [m.amount, txt].filter(Boolean).join('. ');
    if (!txt) return;
    const max = Math.max(20, s.ttsMax | 0);
    if (txt.length > max) txt = txt.slice(0, max) + '…';
    if (s.ttsName) txt = `${m.name}: ${txt}`;
    // A busy chat must not pile up a long queue: past a few waiting lines the new ones are skipped.
    if (speechSynthesis.pending && ++ttsWaiting > 4) return;
    const u = new SpeechSynthesisUtterance(txt);
    const v = speechSynthesis.getVoices().find((x) => x.name === s.ttsVoice);
    if (v) u.voice = v; else u.lang = FC.lang();
    u.rate = s.ttsRate || 1;
    u.volume = Math.min(1, (s.ttsVol ?? 0.8) * (s.volume ?? 1) / 0.6);
    u.onend = u.onerror = () => { ttsWaiting = Math.max(0, ttsWaiting - 1); };
    speechSynthesis.speak(u);
  }
  let ttsWaiting = 0;

  // The same text again within 30 s: the first line gets "×N" instead of a new one.
  const norm = (t) => String(t || '').toLowerCase().replace(/\s+/g, ' ').trim();
  function repeat(m) {
    if (!FC.s.repeats || m.kind !== 'chat' || m.history) return false;
    m.key = norm(m.text);
    if (!m.key) return false;
    const prev = hist.slice(-20).reverse().find((x) => x.kind === 'chat' && x.key === m.key && m.at - x.at < 30e3);
    if (!prev) return false;
    prev.count = (prev.count || 1) + 1;
    const el = [...list.children].find((e) => e.dataset.id === (prev.id || ''));
    if (el) { const n = build(prev); n.style.animation = 'none'; el.replaceWith(n); fadeLater(n, prev); }
    wake();
    return true;
  }

  // Shown on screen (after the delay, if any): history, sound, reading aloud.
  function show(m) {
    if (repeat(m)) return;
    add(m);
    sound(m);
    speak(m);
    if (m.mention && !host.shown && !OBS && !m.history) { missed++; sendTip(); }
  }
  // "Delay": a message waits; a moderator's deletion in the meantime drops it.
  let waiting = [];
  FC.onMessage((m) => {
    m.at = m.at || Date.now();
    if (m.platform === 'yt' && !OBS && !m.history) FC.relay(m);
    if (!OBS) FC.apiPush(`id=${encodeURIComponent(m.id || '')}&login=${encodeURIComponent(m.login || '')}&pf=${m.platform}`, FC.apiMsg(m));
    const d = FC.s.delay | 0;
    if (d > 0 && !m.history) {
      waiting.push(m);
      setTimeout(() => { if (waiting.includes(m)) { waiting = waiting.filter((x) => x !== m); show(m); } }, d * 1000);
    } else show(m);
  });
  // A moderator's removal on one platform: a /clear on Twitch leaves YouTube's messages alone.
  FC.onClear = (c) => {
    const apiPf = FC.apiMsg({ platform: c.platform }).platform;
    if (!OBS) {
      if (c.id) FC.apiPush(`del=${encodeURIComponent(c.id)}&pf=${c.platform || ''}`, { type: 'delete', id: c.id, platform: apiPf });
      else FC.apiPush(`clear=${encodeURIComponent(c.login || '')}&pf=${c.platform || ''}`, { type: 'clear', login: c.login || '', platform: apiPf });
    }
    const hit = (m) => (!c.platform || m.platform === c.platform)
      && ((c.id && m.id === c.id) || (c.login && (m.login || '').toLowerCase() === c.login.toLowerCase()) || (!c.id && !c.login));
    hist = hist.filter((m) => !hit(m));
    waiting = waiting.filter((m) => !hit(m));
    renderAll();
  };

  // Hotkeys of the host that act on the page: peek, sounds off / on, clear, take the featured message off, hush.
  const toast = (txt) => {
    let t = document.getElementById('toast');
    if (!t) { t = document.createElement('div'); t.id = 'toast'; document.body.appendChild(t); }
    t.textContent = txt;
    t.classList.add('on');
    clearTimeout(t.timer);
    t.timer = setTimeout(() => t.classList.remove('on'), 1600);
  };
  window.fcKey = (k) => {
    if (k === 'peek') {
      peekUntil = Date.now() + 6000;
      missed = 0;
      sendTip();
      document.body.classList.add('peek');
      wake();
      renderAll();
      setTimeout(() => { if (!peeking()) { document.body.classList.remove('peek'); renderAll(); } }, 6100);
    } else if (k === 'mute') {
      const s = FC.load();
      s.mute = !s.mute;
      FC.save(s);
      FC.s = FC.load();
      if (s.mute && window.speechSynthesis) speechSynthesis.cancel();
      toast(FC.t(s.mute ? 'Звуки вимкнено' : 'Звуки ввімкнено'));
    } else if (k === 'clear') {
      hist = [];
      back = 0;
      renderAll();
    } else if (k === 'unfeature') {
      fetch('/api/unfeature', { method: 'POST' }).catch(() => {});
    } else if (k === 'hush' && window.speechSynthesis) {
      speechSynthesis.cancel();
      ttsWaiting = 0;
    }
  };

  // Top line: platform states, viewers, uptime (public, via decapi.me), clock — each can be switched off.
  let viewers = '', uptime = '';
  function drawHead() {
    const s = FC.s;
    const st = (k, label) => `<span class="st ${FC.status[k]}"><i></i>${label}${FC.status[k + 'Note'] && FC.status[k] !== 'live' ? ' · ' + FC.t(FC.status[k + 'Note']) : ''}</span>`;
    const left = (s.hdrTw && s.twitchOn && s.twitch ? st('tw', 'Twitch') : '') + (s.hdrYt && s.ytOn && s.youtube ? st('yt', 'YouTube') : '') + (s.hdrKk && s.kickOn && s.kick ? st('kk', 'Kick') : '');
    const right = (s.hdrViewers && viewers ? `<span>${FC.t('{n} глядач.', { n: viewers })}</span>` : '') + (s.hdrUptime && uptime ? `<span>${uptime}</span>` : '') + (s.hdrClock ? `<span>${FC.time(new Date())}</span>` : '');
    // Nothing to show: no line at all (an empty dark strip looked like a broken window).
    head.innerHTML = left || right ? left + '<span class="sp"></span>' + right : '';
  }
  async function stats() {
    const ch = FC.s.twitch;
    if (!ch || !FC.s.showHeader) return;
    const get = (p) => fetch(`https://decapi.me/twitch/${p}/${encodeURIComponent(ch)}`).then((r) => r.text()).catch(() => '');
    const [v, u] = await Promise.all([get('viewercount'), get('uptime')]);
    viewers = /^\d+$/.test(v.trim()) ? v.trim() : '';
    if (/offline/i.test(u) || !/(hour|minute)/.test(u)) uptime = '';
    else { const h = +(u.match(/(\d+) hour/) || [0, 0])[1], mi = +(u.match(/(\d+) minute/) || [0, 0])[1]; uptime = `${h}:${String(mi).padStart(2, '0')}`; }
    drawHead();
  }
  // The tray tip names the state of each set channel.
  let tip = '';
  const sendTip = () => {
    const s = FC.s, lines = ['Foldback Chat'];
    if (s.twitchOn && s.twitch) lines.push('Twitch: ' + FC.statusText(FC.status.tw, FC.status.twNote));
    if (s.ytOn && s.youtube) lines.push('YouTube: ' + FC.statusText(FC.status.yt, FC.status.ytNote));
    if (s.kickOn && s.kick) lines.push('Kick: ' + FC.statusText(FC.status.kk, FC.status.kkNote));
    if (missed) lines.push(FC.t('Згадок, поки чат сховано: {n}', { n: missed }));
    if (s.mute) lines.push(FC.t('Звуки вимкнено'));
    if (lines.join('\n') !== tip) { tip = lines.join('\n'); FC.host('tip', tip); }
  };
  const sendStatus = () => FC.apiPush('', { type: 'status', twitch: FC.status.tw, youtube: FC.status.yt, kick: FC.status.kk, twitchNote: FC.status.twNote || '', youtubeNote: FC.status.ytNote || '', kickNote: FC.status.kkNote || '' });
  FC.onStatus(() => { drawHead(); if (!hist.length) renderAll(); if (!OBS) { sendTip(); sendStatus(); } });
  setInterval(stats, 60e3);
  setInterval(() => { if (FC.s.hdrClock) drawHead(); }, 15e3);

  // Host state (lock, hotkeys) pushed by the app, also fetched on load. The OBS source is always locked.
  window.fcHost = (st) => {
    Object.assign(host, st, OBS ? { locked: true } : {});
    if (host.shown && missed) { missed = 0; sendTip(); }
    document.body.classList.toggle('locked', !!host.locked);
    if (host.locked && back) { back = 0; renderAll(); }
    if (!hist.length) renderAll();
    hint.textContent = FC.t('Тягни — перемістити · краї — розмір · {hk} — закріпити', { hk: host.hk?.[1] || 'Alt+Shift+X' });
  };
  FC.state().then(window.fcHost);
  // The host's own texts (tray menu, window titles) follow the page language.
  let lang = '';
  const sendLang = () => { if (!OBS && FC.lang() !== lang) { lang = FC.lang(); FC.host('lang', lang); window.fcHost({}); } };

  // Test messages from the settings page: through the shared storage here, through /events in the OBS source.
  const test = (t) => FC.emit({ platform: t.platform || 'tw', kind: t.kind || 'chat', id: 'test' + Date.now(), login: t.name.toLowerCase(), name: t.name, text: t.text || '', parts: [{ t: t.text || '' }], first: !!t.first, badges: t.badges || {}, amount: t.amount || '', reply: t.reply || null, highlighted: !!t.highlighted, reward: !!t.reward, color: t.color || '' });
  if (OBS) {
    const es = new EventSource('/events');
    // OBS may start before the app: once the host answers (and after every reconnect) the settings are read again.
    es.onopen = () => FC.pull();
    // Settings changed: the file, and own sounds (the alerts source plays the event sound).
    es.addEventListener('settings', () => FC.pull().then(() => { if (ALERTS) FC.pullSounds(); }));
    if (!FEAT && !ALERTS) es.addEventListener('test', (e) => { try { test(JSON.parse(e.data)); } catch { /* not a test message */ } });
  } else {
    addEventListener('storage', (e) => { if (e.key === 'fc.test' && e.newValue) test(JSON.parse(e.newValue)); });
  }

  // The featured source: one card, as in the chat but larger; it leaves after featSec seconds (the host is told,
  // so the dock shows it as taken off too).
  let featured = null, featTimer = 0;
  function feature(a) {
    clearTimeout(featTimer);
    const old = list.firstChild;
    if (old) { old.classList.add('gone'); setTimeout(() => old.remove(), 800); }
    featured = a;
    if (!a) return;
    list.appendChild(build(FC.fromApi(a)));
    if (FC.s.featSec > 0) featTimer = setTimeout(() => fetch('/api/unfeature?id=' + encodeURIComponent(a.id || ''), { method: 'POST' }).catch(() => {}), FC.s.featSec * 1000);
  }
  if (FEAT) {
    const api = new EventSource('/api/events');
    api.onmessage = (e) => { try { const d = JSON.parse(e.data); if (d.type === 'featured' && (d.message?.id || null) !== (featured?.id || null)) feature(d.message); } catch { /* not JSON */ } };
  }

  // The alerts source: events wait in a queue and show one at a time, as a card (like the chat, larger) or a bar
  // that drops in from the top, each with the events sound.
  const queue = [];
  let alerting = false;
  function alertBar(m) {
    const el = document.createElement('div');
    el.className = 'abar';
    el.style.setProperty('--c', m.kind === 'raid' ? 'var(--ac)' : m.kind === 'follow' ? '#69db7c' : m.kind === 'donation' || m.platform === 'yt' ? '#ffcf5a' : 'var(--lav)');
    el.insertAdjacentHTML('beforeend', ICON[m.platform] || '');
    const n = document.createElement('b'); n.textContent = m.name;
    const a = document.createElement('span'); a.className = 'aam'; a.textContent = m.amount;
    const x = document.createElement('span'); x.className = 'atx'; x.textContent = m.text || '';
    el.append(n, a, x);
    return el;
  }
  function nextAlert() {
    if (alerting || !queue.length) return;
    alerting = true;
    const m = FC.fromApi(queue.shift());
    const el = FC.s.alertStyle === 'bar' ? alertBar(m) : build(m);
    el.classList.add('alert');
    list.replaceChildren(el);
    FC.play('event');
    setTimeout(() => {
      el.classList.add('gone');
      setTimeout(() => { el.remove(); alerting = false; nextAlert(); }, 700);
    }, Math.max(2, FC.s.alertSec || 6) * 1000);
  }
  if (ALERTS) {
    const api = new EventSource('/api/events');
    api.onmessage = (e) => { try { const d = JSON.parse(e.data); if (d.type === 'message' && d.kind && d.kind !== 'chat') { queue.push(d); nextAlert(); } } catch { /* not JSON */ } };
  }

  let cur = '';
  function connect() {
    if (FEAT || ALERTS) return;
    const s = FC.s;
    const tw = [s.twitch, s.twitchOn].join('|'), yt = [s.youtube, s.ytOn].join('|'), kk = [s.kick, s.kickOn, s.e7tv].join('|'), ext = [s.alertBoxUrl, s.donUrl].join('|');
    const [ptw, pyt, pkk, pext] = cur ? cur.split('#') : ['', '', '', ''];
    if (tw !== ptw) FC.twitch(s.twitch);
    // The emote services switched: the set is loaded again without reconnecting the chat.
    else if (FC.roomId) FC.loadEmotes(FC.roomId);
    if (yt !== pyt) FC.youtube(s.youtube);
    if (kk !== pkk) FC.kick(FC.KICK ? s.kick : '');
    // Фолови й Donatello — лише з головного вікна: джерела OBS не мають читати ті самі фіди двічі.
    if (!FC.IS_OBS && ext !== pext) { FC.follows(s.alertBoxUrl); FC.donatello(s.donUrl); }
    if (tw !== ptw) stats();
    cur = [tw, yt, kk, ext].join('#');
  }
  FC.onChange(() => { apply(); wake(); connect(); sendLang(); if (!OBS) sendTip(); });
  apply();
  wake();
  // Channels only once the settings file is read: the page storage may be stale or empty.
  FC.ready.then((hasHost) => {
    connect();
    sendLang();
    // The featured and alerts sources have no chat connection of their own: Twitch badge pictures are loaded here.
    if (FEAT || ALERTS) FC.loadBadges(FC.s.twitch);
    if (OBS) return;
    sendTip();
    // First start (or no channel left): the settings open on the channels page.
    const s = FC.s;
    if (hasHost && !s.twitch && !s.youtube && !s.kick) {
      try { localStorage.setItem('fc.page', 'channels'); } catch { /* storage unavailable */ }
      FC.host('settings');
    }
  });
})();
