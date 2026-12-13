#![windows_subsystem = "windows"]
//! Foldback Chat: Twitch + YouTube chat in a transparent always-on-top window over the game, plus a
//! settings window. The overlay uses WebView2 visual hosting (DirectComposition) so its background is
//! truly transparent; "locked" makes the window click-through. OBS never sees it: the game capture
//! takes only the game. For the stream itself the same chat is an OBS browser source (/obs).
//! The pages talk to this host over the local HTTP server (net.rs).

mod api;
mod net;

use std::{
    cell::RefCell,
    ffi::c_void,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
};

use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2CompositionControllerCompletedHandler, CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_COLOR, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Controller2, ICoreWebView2Environment, ICoreWebView2Environment3,
        ICoreWebView2EnvironmentOptions, ICoreWebView2ExecuteScriptCompletedHandler,
    },
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, COLORREF, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            DirectComposition::{DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2},
            Dwm::{DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
            Gdi::{
                BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, EnumDisplayMonitors, FillRect, FrameRect, GetMonitorInfoW, HDC, HGDIOBJ, HMONITOR, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
                MONITOR_DEFAULTTONULL, MonitorFromPoint, MonitorFromRect, MonitorFromWindow, PAINTSTRUCT,
            },
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW},
            Threading::{CreateMutexW, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey},
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
                ShellExecuteW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR, w},
};

const WM_CMD: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
/// Sent by a second copy: open the settings of the running one.
const WM_OPEN: u32 = WM_APP + 3;
const TIMER_TOP: usize = 1;
/// "Peek" showed a hidden chat for a moment: this timer hides it again.
const TIMER_PEEK: usize = 2;
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Hotkeys: show / hide, lock, settings, peek, sounds off / on, clear, take the featured message off, hush the reading.
const HK_N: usize = 8;
const HK_DEFAULT: [&str; HK_N] = ["Alt+Shift+C", "Alt+Shift+X", "Alt+Shift+S", "Alt+Shift+Z", "-", "-", "-", "-"];

static MAIN: AtomicIsize = AtomicIsize::new(0);
/// WM_CMD carries a pointer to a String; this token in wParam (random per start) proves the message came from our own
/// HTTP thread, so a message another process posts to the window can't make us free a foreign pointer.
static CMD_TOKEN: AtomicIsize = AtomicIsize::new(0);
/// Set while the chat window is moved by the app itself (a game's place, another monitor): WM_DPICHANGED must not
/// rescale those rects, only a drag by hand.
static PLACING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct App {
    main: HWND,
    ov: HWND,
    set: HWND,
    env: Option<ICoreWebView2Environment>,
    ov_ctl: Option<ICoreWebView2Controller>,
    ov_wv: Option<ICoreWebView2>,
    dcomp: Option<(IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2)>,
    set_ctl: Option<ICoreWebView2Controller>,
    set_creating: bool,
    set_pending: bool,
    locked: bool,
    shown: bool,
    /// Usual place of the chat; with `per_game`, a fullscreen game may have its own (`games`).
    base: RECT,
    per_game: bool,
    games: Vec<(String, RECT)>,
    /// Exe of the fullscreen foreground game ("" — none), checked every 2 s.
    game: String,
    /// Show the chat while OBS runs, hide it when OBS closes; `obs_seen` — OBS state at the last check.
    obs_only: bool,
    obs_seen: Option<bool>,
    /// Resizing by hand: the window keeps its size until the drag ends, an outline (`frame`) shows `size_to`.
    sizing: bool,
    size_to: RECT,
    frame: HWND,
    /// Language of the host's own texts ("uk", "en"), set by the pages.
    lang: String,
    hk: [String; HK_N],
    hk_busy: [bool; HK_N],
    /// The chat window is left out of screen capture (OBS display capture, recorders).
    nocap: bool,
    /// The "exclusive fullscreen covers the chat" tip was shown (once per run).
    fs_tip: bool,
    taskbar_msg: u32,
    icon: HICON,
    /// Tray tip: the app name and the state of each channel, set by the overlay page.
    tip: String,
    /// Settings window in the page's theme: title bar background and text (0xRRGGBB), light mode.
    caption: Option<(u32, u32, bool)>,
    /// Tray menu: a card page (/menu) in a popup window, made at start and shown by the tray icon. `menu_at` — the
    /// cursor when it opened, `menu_h` — the card's height in CSS pixels (the page reports it).
    menu: HWND,
    menu_ctl: Option<ICoreWebView2Controller>,
    menu_at: POINT,
    menu_h: i32,
}

const TR_LANGS: [&str; 8] = ["en", "de", "fr", "es", "pt", "pl", "it", "tr"];
/// Host texts: Ukrainian key, then the languages of TR_LANGS in order.
const TR: [(&str, [&str; 8]); 11] = [
    (
        "Гра на весь екран перекриває чат",
        ["The fullscreen game covers the chat", "Das Vollbildspiel verdeckt den Chat", "Le jeu en plein écran cache le chat", "El juego a pantalla completa tapa el chat", "O jogo em tela cheia cobre o chat", "Gra na pełnym ekranie zasłania czat", "Il gioco a schermo intero copre la chat", "Tam ekran oyun sohbeti kapatıyor"],
    ),
    (
        "Переведи гру у вікно без рамок (borderless) — тоді чат буде видно поверх неї.",
        [
            "Switch the game to borderless windowed mode, and the chat will show over it.",
            "Stell das Spiel auf randloses Fenster (borderless) um, dann ist der Chat darüber zu sehen.",
            "Passe le jeu en fenêtré sans bordure (borderless) : le chat s'affichera par-dessus.",
            "Pon el juego en ventana sin bordes (borderless) y el chat se verá encima.",
            "Coloque o jogo em janela sem bordas (borderless) e o chat aparecerá por cima.",
            "Przełącz grę w okno bez ramek (borderless) — wtedy czat będzie widoczny nad nią.",
            "Metti il gioco in finestra senza bordi (borderless) e la chat apparirà sopra.",
            "Oyunu kenarlıksız pencere (borderless) moduna al; sohbet üstünde görünür.",
        ],
    ),
    ("Налаштування", ["Settings", "Einstellungen", "Paramètres", "Ajustes", "Configurações", "Ustawienia", "Impostazioni", "Ayarlar"]),
    ("Показувати чат", ["Show chat", "Chat anzeigen", "Afficher le chat", "Mostrar el chat", "Mostrar o chat", "Pokazuj czat", "Mostra la chat", "Sohbeti göster"]),
    (
        "Закріпити (клацання крізь чат)",
        ["Lock (clicks go through)", "Fixieren (Klicks gehen durch)", "Verrouiller (les clics passent)", "Fijar (los clics pasan)", "Fixar (os cliques passam)", "Zablokuj (kliknięcia przechodzą)", "Blocca (i clic passano)", "Sabitle (tıklamalar geçer)"],
    ),
    (
        "Повернути вікно на місце",
        ["Reset window position", "Fensterposition zurücksetzen", "Remettre la fenêtre en place", "Restablecer la posición de la ventana", "Redefinir a posição da janela", "Przywróć położenie okna", "Ripristina la posizione della finestra", "Pencereyi yerine getir"],
    ),
    ("Вихід", ["Exit", "Beenden", "Quitter", "Salir", "Sair", "Wyjdź", "Esci", "Çıkış"]),
    (
        "Foldback Chat — налаштування",
        ["Foldback Chat — settings", "Foldback Chat — Einstellungen", "Foldback Chat — paramètres", "Foldback Chat — ajustes", "Foldback Chat — configurações", "Foldback Chat — ustawienia", "Foldback Chat — impostazioni", "Foldback Chat — ayarlar"],
    ),
    (
        "Порт 8792 зайнятий: Foldback Chat не може запуститися.",
        [
            "Port 8792 is busy: Foldback Chat can't start.",
            "Port 8792 ist belegt: Foldback Chat kann nicht starten.",
            "Le port 8792 est occupé : Foldback Chat ne peut pas démarrer.",
            "El puerto 8792 está ocupado: Foldback Chat no puede iniciarse.",
            "A porta 8792 está ocupada: o Foldback Chat não pode iniciar.",
            "Port 8792 jest zajęty: Foldback Chat nie może się uruchomić.",
            "La porta 8792 è occupata: Foldback Chat non può avviarsi.",
            "8792 numaralı bağlantı noktası meşgul: Foldback Chat başlatılamıyor.",
        ],
    ),
    (
        "Не вдалося створити вікно чату (WebView2).",
        [
            "Couldn't create the chat window (WebView2).",
            "Das Chatfenster konnte nicht erstellt werden (WebView2).",
            "Impossible de créer la fenêtre du chat (WebView2).",
            "No se pudo crear la ventana del chat (WebView2).",
            "Não foi possível criar a janela do chat (WebView2).",
            "Nie udało się utworzyć okna czatu (WebView2).",
            "Impossibile creare la finestra della chat (WebView2).",
            "Sohbet penceresi oluşturulamadı (WebView2).",
        ],
    ),
    (
        "Потрібен Microsoft Edge WebView2 Runtime.",
        [
            "Microsoft Edge WebView2 Runtime is required.",
            "Microsoft Edge WebView2 Runtime wird benötigt.",
            "Microsoft Edge WebView2 Runtime est nécessaire.",
            "Se necesita Microsoft Edge WebView2 Runtime.",
            "É necessário o Microsoft Edge WebView2 Runtime.",
            "Wymagany jest Microsoft Edge WebView2 Runtime.",
            "È necessario Microsoft Edge WebView2 Runtime.",
            "Microsoft Edge WebView2 Runtime gerekli.",
        ],
    ),
];

/// Host texts in the page language (a missing language or key stays Ukrainian).
fn tr(uk: &'static str) -> &'static str {
    let lang = app(|a| a.lang.clone());
    let Some(i) = TR_LANGS.iter().position(|l| *l == lang) else { return uk };
    TR.iter().find(|(k, _)| *k == uk).map_or(uk, |(_, v)| v[i])
}

const REPO: &str = "https://github.com/Fenderenko/FoldbackChat";

thread_local! {
    static APP: RefCell<App> = RefCell::new(App::default());
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| f(&mut a.borrow_mut()))
}

const DIR: &str = "Foldback Chat";
/// Folder and autostart name before the rename.
const OLD: &str = "FndrChat";

fn env_dir(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| ".".into()))
}

fn data_dir() -> PathBuf {
    let d = env_dir("APPDATA").join(DIR);
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Also holds the pages' settings (localStorage of the WebView2 profile).
fn webview_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join(DIR).join("WebView2")
}

/// The app was called FndrChat: its folders (window places, keys, the WebView2 profile with the settings)
/// and autostart move to the new name once.
fn migrate_old_name() {
    for var in ["APPDATA", "LOCALAPPDATA"] {
        let (old, new) = (env_dir(var).join(OLD), env_dir(var).join(DIR));
        if old.is_dir() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("FndrChat"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("FndrChat"));
            set_autostart(true);
        }
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(None, true, w!("Local\\FoldbackChatSingleton"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(w!("FoldbackChatMain"), PCWSTR::null()) {
                // This copy was started by the user, so it may hand the foreground on: the settings open in front.
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(h), WM_OPEN, WPARAM(0), LPARAM(0));
            }
            return;
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let icon = LoadImageW(Some(inst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, 0, 0, LR_DEFAULTSIZE).map(|h| HICON(h.0)).unwrap_or_default();
        let small = LoadImageW(Some(inst.into()), PCWSTR(1 as *const u16), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or(icon);
        // One PCWSTR for the menu class: the class style below tells it apart by pointer.
        let menu_class = w!("FoldbackChatMenu");
        let classes: [(PCWSTR, WNDPROC, Option<windows::Win32::Graphics::Gdi::HBRUSH>); 5] = [
            (w!("FoldbackChatMain"), Some(main_proc), None),
            (w!("FoldbackChatOverlay"), Some(overlay_proc), None),
            (w!("FoldbackChatSettings"), Some(settings_proc), Some(CreateSolidBrush(COLORREF(0x100f0f)))),
            (w!("FoldbackChatFrame"), Some(frame_proc), None),
            (menu_class, Some(menu_proc), Some(CreateSolidBrush(COLORREF(0x100f0f)))),
        ];
        for (name, proc_, bg) in classes {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                // The tray card casts a shadow like a menu.
                style: if name == menu_class { CS_DROPSHADOW } else { WNDCLASS_STYLES(0) },
                lpfnWndProc: proc_,
                hInstance: inst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hIcon: icon,
                hIconSm: small,
                hbrBackground: bg.unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassExW(&wc);
        }
        let Ok(main) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("FoldbackChatMain"), w!("Foldback Chat"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(inst.into()), None) else { return };
        MAIN.store(main.0 as isize, Ordering::Relaxed);
        let taskbar_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        migrate_old_name();
        let hk = load_hotkeys();
        let (rect, locked, shown, per_game, obs_only, nocap) = load_window();
        let games = load_games();
        let lang = std::fs::read_to_string(data_dir().join("lang.txt")).unwrap_or_default().trim().to_string();
        app(|a| {
            a.main = main;
            a.taskbar_msg = taskbar_msg;
            a.icon = tray_icon();
            a.hk = hk;
            a.locked = locked;
            a.shown = shown;
            a.base = rect;
            a.per_game = per_game;
            a.games = games;
            a.obs_only = obs_only;
            a.nocap = nocap;
            a.lang = lang;
        });
        // Any value that differs per start will do: the clock's nanoseconds and the process id.
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        CMD_TOKEN.store((nanos as isize ^ (GetCurrentProcessId() as isize) << 20) | 1, Ordering::Relaxed);
        // Sent, not posted: /cmd answers after the command is done, so the page reads the new /state at once.
        if !net::start(Box::new(|q| {
            let h = HWND(MAIN.load(Ordering::Relaxed) as *mut c_void);
            let p = Box::into_raw(Box::new(q));
            SendMessageW(h, WM_CMD, Some(WPARAM(CMD_TOKEN.load(Ordering::Relaxed) as usize)), Some(LPARAM(p as isize)));
        })) {
            MessageBoxW(None, &HSTRING::from(tr("Порт 8792 зайнятий: Foldback Chat не може запуститися.")), w!("Foldback Chat"), MB_ICONERROR);
            return;
        }
        tray(true);
        register_hotkeys();
        fix_autostart_path();
        // "With OBS": decided before the window shows, so starting with Windows doesn't flash the chat.
        if obs_only {
            let run = obs_running();
            app(|a| {
                a.shown = run;
                a.obs_seen = Some(run);
            });
        }
        create_overlay_window(rect);
        apply_nocap();
        update_state();
        create_env();
        SetTimer(Some(main), TIMER_TOP, 2000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        tray(false);
    }
}

// ---------- persistence ----------

fn load_hotkeys() -> [String; HK_N] {
    let s = std::fs::read_to_string(data_dir().join("hotkeys.txt")).unwrap_or_default();
    let mut l = s.lines();
    std::array::from_fn(|i| l.next().map(str::trim).filter(|x| !x.is_empty()).unwrap_or(HK_DEFAULT[i]).to_string())
}

fn save_hotkeys() {
    let s = app(|a| a.hk.join("\n"));
    let _ = std::fs::write(data_dir().join("hotkeys.txt"), s);
}

/// window.txt "x y w h locked shown per_game obs_only nocap": usual window rect in screen pixels and the flags.
/// Default: right side of the primary screen.
fn load_window() -> (RECT, bool, bool, bool, bool, bool) {
    let s = std::fs::read_to_string(data_dir().join("window.txt")).unwrap_or_default();
    let v: Vec<i32> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    let flag = |i: usize| v.get(i).is_some_and(|&x| x != 0);
    if v.len() >= 6 && v[2] > 80 && v[3] > 80 {
        let r = RECT { left: v[0], top: v[1], right: v[0] + v[2], bottom: v[1] + v[3] };
        // A monitor unplugged since: the saved place is off every screen, so the chat comes back to the default one.
        return (if on_screen(&r) { r } else { default_rect() }, flag(4), flag(5), flag(6), flag(7), flag(8));
    }
    (default_rect(), false, true, false, false, false)
}

/// Some part of the rect is on a connected monitor.
fn on_screen(r: &RECT) -> bool {
    unsafe { !MonitorFromRect(r, MONITOR_DEFAULTTONULL).is_invalid() }
}

/// games.txt: one line per game, "x y w h exe" (the exe name may contain spaces).
fn load_games() -> Vec<(String, RECT)> {
    let s = std::fs::read_to_string(data_dir().join("games.txt")).unwrap_or_default();
    s.lines()
        .filter_map(|l| {
            let mut it = l.splitn(5, ' ');
            let v: Vec<i32> = it.by_ref().take(4).filter_map(|x| x.parse().ok()).collect();
            let exe = it.next()?.trim().to_string();
            let r = RECT { left: *v.first()?, top: *v.get(1)?, right: v.first()? + v.get(2)?, bottom: v.get(1)? + v.get(3)? };
            (v.len() == 4 && v[2] > 80 && v[3] > 80 && !exe.is_empty() && on_screen(&r)).then_some((exe, r))
        })
        .collect()
}

fn save_games() {
    let s = app(|a| a.games.iter().map(|(e, r)| format!("{} {} {} {} {e}\n", r.left, r.top, r.right - r.left, r.bottom - r.top)).collect::<String>());
    let _ = std::fs::write(data_dir().join("games.txt"), s);
}

fn default_rect() -> RECT {
    let (cx, sc) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetDpiForWindow(GetDesktopWindow()).max(96) as f64 / 96.0) };
    let (w, h) = ((420.0 * sc) as i32, (620.0 * sc) as i32);
    RECT { left: cx - w - (40.0 * sc) as i32, top: (140.0 * sc) as i32, right: cx - (40.0 * sc) as i32, bottom: (140.0 * sc) as i32 + h }
}

fn save_window() {
    let (r, locked, shown, per_game, obs_only, nocap) = app(|a| (a.base, a.locked, a.shown, a.per_game, a.obs_only, a.nocap));
    let _ = std::fs::write(
        data_dir().join("window.txt"),
        format!("{} {} {} {} {} {} {} {} {}", r.left, r.top, r.right - r.left, r.bottom - r.top, locked as u8, shown as u8, per_game as u8, obs_only as u8, nocap as u8),
    );
}

/// "Hide from screen capture": OBS display capture, Discord and recorders get nothing where the chat is.
fn apply_nocap() {
    let (ov, on) = app(|a| (a.ov, a.nocap));
    unsafe {
        let _ = SetWindowDisplayAffinity(ov, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
    }
}

/// Peek: the page shows its last messages for a few seconds; a hidden window shows for that time too.
fn peek() {
    exec_overlay("window.fcKey&&fcKey('peek')");
    let (main, ov, ctl, shown) = app(|a| (a.main, a.ov, a.ov_ctl.clone(), a.shown));
    if shown {
        return;
    }
    unsafe {
        let _ = ShowWindow(ov, SW_SHOWNOACTIVATE);
        if let Some(c) = ctl {
            let _ = c.SetIsVisible(true);
        }
        SetTimer(Some(main), TIMER_PEEK, 6500, None);
    }
}

/// A tray balloon (Windows notification) with a title and a text.
fn balloon(title: &str, text: &str) {
    let main = app(|a| a.main);
    let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: main, uID: 1, uFlags: NIF_INFO, dwInfoFlags: NIIF_INFO, ..Default::default() };
    for (i, c) in title.encode_utf16().take(nid.szInfoTitle.len() - 1).enumerate() {
        nid.szInfoTitle[i] = c;
    }
    for (i, c) in text.encode_utf16().take(nid.szInfo.len() - 1).enumerate() {
        nid.szInfo[i] = c;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

/// A game in exclusive fullscreen (Direct3D) covers every window: the streamer is told once how to fix it.
fn fullscreen_tip() {
    if app(|a| a.fs_tip || !a.shown) {
        return;
    }
    if unsafe { SHQueryUserNotificationState() }.is_ok_and(|q| q == QUNS_RUNNING_D3D_FULL_SCREEN) {
        app(|a| a.fs_tip = true);
        balloon(tr("Гра на весь екран перекриває чат"), tr("Переведи гру у вікно без рамок (borderless) — тоді чат буде видно поверх неї."));
    }
}

/// "With OBS": the chat follows OBS — shown when it starts, hidden when it closes; in between the keys still work.
fn follow_obs() {
    if !app(|a| a.obs_only) {
        return;
    }
    let run = obs_running();
    if app(|a| a.obs_seen) == Some(run) {
        return;
    }
    app(|a| a.obs_seen = Some(run));
    set_shown(run);
}

/// OBS is found by its process name (works for an OBS running as administrator too).
fn obs_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut pe).is_ok();
        while more {
            let n = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            if matches!(String::from_utf16_lossy(&pe.szExeFile[..n]).to_ascii_lowercase().as_str(), "obs64.exe" | "obs32.exe" | "obs.exe") {
                found = true;
                break;
            }
            more = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn set_obs_only(on: bool) {
    app(|a| {
        a.obs_only = on;
        a.obs_seen = None;
    });
    if on && !autostart() {
        set_autostart(true);
    }
    save_window();
    follow_obs();
    update_state();
}

/// The window was moved or resized by hand: that is the place of the current game, or the usual one.
fn store_rect() {
    let hwnd = app(|a| a.ov);
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let game = app(|a| {
        if a.per_game && !a.game.is_empty() {
            let g = a.game.clone();
            match a.games.iter_mut().find(|(e, _)| *e == g) {
                Some(x) => x.1 = r,
                None => a.games.push((g, r)),
            }
            true
        } else {
            a.base = r;
            false
        }
    });
    if game {
        save_games();
        update_state();
    } else {
        save_window();
    }
}

fn move_overlay(r: RECT) {
    let hwnd = app(|a| a.ov);
    unsafe {
        let mut cur = RECT::default();
        let _ = GetWindowRect(hwnd, &mut cur);
        if cur != r {
            PLACING.store(true, Ordering::Relaxed);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
            PLACING.store(false, Ordering::Relaxed);
        }
    }
}

/// Place for the current game, or the usual one.
fn place_for_game() -> RECT {
    app(|a| a.games.iter().find(|(e, _)| a.per_game && !a.game.is_empty() && *e == a.game).map(|x| x.1).unwrap_or(a.base))
}

/// Per-game places: follows the foreground window. A game is a window without a title bar that covers its
/// whole monitor (borderless or fullscreen); our own windows leave the current game as it is.
fn follow_game() {
    if !app(|a| a.per_game) {
        return;
    }
    let Some(key) = foreground_game() else { return };
    if app(|a| a.game == key) {
        return;
    }
    app(|a| a.game = key);
    move_overlay(place_for_game());
    update_state();
}

/// Some("") — no game in front, Some(exe) — a game, None — one of our windows is in front.
fn foreground_game() -> Option<String> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return Some(String::new());
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return Some(String::new());
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(fg, &mut cls) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]);
        if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return Some(String::new());
        }
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 {
            return Some(String::new());
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(fg, &mut r);
        let m = monitor_rect(fg);
        if r.left > m.left || r.top > m.top || r.right < m.right || r.bottom < m.bottom {
            return Some(String::new());
        }
        Some(exe_name(pid).unwrap_or_default())
    }
}

fn exe_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        ok.then(|| path.rsplit('\\').next().unwrap_or_default().to_lowercase()).filter(|s| !s.is_empty())
    }
}

fn set_per_game(on: bool) {
    app(|a| {
        a.per_game = on;
        a.game.clear();
    });
    move_overlay(place_for_game());
    save_window();
    update_state();
}

fn forget_game(exe: &str) {
    let here = app(|a| {
        a.games.retain(|(e, _)| e != exe);
        a.game == exe
    });
    save_games();
    if here {
        move_overlay(place_for_game());
    }
    update_state();
}

fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Foldback Chat"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

/// The exe may have been moved since autostart was turned on: point it at this one.
fn fix_autostart_path() {
    if autostart() {
        set_autostart(true);
    }
}

fn set_autostart(on: bool) {
    unsafe {
        if on {
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let v: Vec<u16> = format!("\"{exe}\"").encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Foldback Chat"), REG_SZ.0, Some(v.as_ptr() as *const c_void), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("Foldback Chat"));
        }
    }
}

/// Host state for the pages (/state), also pushed to the overlay.
fn update_state() {
    let (locked, shown, hk, per_game, game, games, obs_only, busy, nocap) =
        app(|a| (a.locked, a.shown, a.hk.clone(), a.per_game, a.game.clone(), a.games.iter().map(|g| g.0.clone()).collect::<Vec<_>>(), a.obs_only, a.hk_busy, a.nocap));
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let games = games.iter().map(|g| format!("\"{}\"", esc(g))).collect::<Vec<_>>().join(",");
    let mons = monitors();
    let ov = app(|a| a.ov);
    let here = unsafe { MonitorFromWindow(ov, MONITOR_DEFAULTTONEAREST) };
    let monitor = mons.iter().position(|m| m.0 == here).map_or(-1, |i| i as i64);
    let mons = mons.iter().map(|(_, r, p)| format!("{{\"w\":{},\"h\":{},\"primary\":{p}}}", r.right - r.left, r.bottom - r.top)).collect::<Vec<_>>().join(",");
    let hk = hk.iter().map(|k| format!("\"{}\"", esc(k))).collect::<Vec<_>>().join(",");
    let busy = busy.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(",");
    let json = format!(
        "{{\"locked\":{locked},\"shown\":{shown},\"autostart\":{},\"hk\":[{hk}],\"hkbusy\":[{busy}],\"pergame\":{per_game},\"game\":\"{}\",\"games\":[{games}],\"obsonly\":{obs_only},\"nocap\":{nocap},\"monitors\":[{mons}],\"monitor\":{monitor},\"accent\":\"#{:06x}\",\"light\":{},\"version\":\"{}\",\"port\":{}}}",
        autostart(),
        esc(&game),
        win_accent(),
        reg_dword(PERSONALIZE, w!("AppsUseLightTheme")).is_some_and(|v| v != 0),
        env!("CARGO_PKG_VERSION"),
        net::PORT
    );
    *net::STATE.lock().unwrap() = json.clone();
    exec_overlay(&format!("window.fcHost&&fcHost({json})"));
}

// ---------- hotkeys ----------

fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut m = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for t in s.split('+').map(|t| t.trim().to_ascii_uppercase()) {
        match t.as_str() {
            "CTRL" | "CONTROL" => m |= MOD_CONTROL,
            "ALT" => m |= MOD_ALT,
            "SHIFT" => m |= MOD_SHIFT,
            "WIN" => m |= MOD_WIN,
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => key = Some(k.as_bytes()[0] as u32),
            k if k.starts_with('F') && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => key = Some(0x70 + k[1..].parse::<u32>().unwrap() - 1),
            _ => return None,
        }
    }
    key.filter(|_| m.0 != 0).map(|k| (m, k))
}

/// "-" is no key. A key another app already holds can't be registered: `hk_busy` tells the settings page.
fn register_hotkeys() {
    let (main, hk) = app(|a| (a.main, a.hk.clone()));
    let mut busy = [false; HK_N];
    for (i, s) in hk.iter().enumerate() {
        unsafe {
            let _ = UnregisterHotKey(Some(main), i as i32 + 1);
            if let Some((m, vk)) = parse_hotkey(s) {
                busy[i] = RegisterHotKey(Some(main), i as i32 + 1, m | MOD_NOREPEAT, vk).is_err();
            }
        }
    }
    app(|a| a.hk_busy = busy);
}

// ---------- tray ----------

fn tray(add: bool) {
    tray_msg(if add { NIM_ADD } else { NIM_DELETE });
}

fn tray_msg(op: NOTIFY_ICON_MESSAGE) {
    let (main, icon, tip) = app(|a| (a.main, a.icon, a.tip.clone()));
    let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: main, uID: 1, uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP, uCallbackMessage: WM_TRAY, hIcon: icon, ..Default::default() };
    let tip = if tip.is_empty() { "Foldback Chat".to_string() } else { tip };
    // szTip holds 128 UTF-16 units with the closing zero.
    for (i, c) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
        nid.szTip[i] = c;
    }
    unsafe {
        let _ = Shell_NotifyIconW(op, &nid);
    }
}

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

fn reg_dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    (unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut n)) } == ERROR_SUCCESS).then_some(v)
}

/// Light taskbar (Windows "apps / system" light mode for the taskbar).
fn taskbar_light() -> bool {
    reg_dword(PERSONALIZE, w!("SystemUsesLightTheme")).is_some_and(|v| v != 0)
}

/// The Windows accent colour as 0xRRGGBB (the registry keeps it as 0xAABBGGRR); Windows' default blue without one.
fn win_accent() -> u32 {
    reg_dword(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).map_or(0x0078d4, |v| (v & 0xff) << 16 | (v & 0xff00) | (v >> 16 & 0xff))
}

/// The leaf alone, light on a dark taskbar and dark on a light one (icon groups 2 / 3, see build.rs).
fn tray_icon() -> HICON {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let id = if taskbar_light() { 3 } else { 2 };
        LoadImageW(Some(inst.into()), PCWSTR(id as *const u16), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR).map(|h| HICON(h.0)).unwrap_or_default()
    }
}

/// The taskbar switched between light and dark.
fn tray_theme() {
    let icon = tray_icon();
    if icon.is_invalid() {
        return;
    }
    let old = app(|a| std::mem::replace(&mut a.icon, icon));
    tray_msg(NIM_MODIFY);
    unsafe {
        let _ = DestroyIcon(old);
    }
}

/// The tray card; the plain Windows menu until the card's page exists (WebView2 still starting).
fn tray_menu() {
    if app(|a| a.menu_ctl.is_some()) {
        show_menu();
        return;
    }
    let (main, shown, locked) = app(|a| (a.main, a.shown, a.locked));
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let ck = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
        let item = |flags, id, s: &'static str| {
            let _ = AppendMenuW(m, flags, id, &HSTRING::from(tr(s)));
        };
        item(MF_STRING, 1, "Налаштування");
        item(ck(shown), 2, "Показувати чат");
        item(ck(locked), 3, "Закріпити (клацання крізь чат)");
        item(MF_STRING, 4, "Повернути вікно на місце");
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        item(MF_STRING, 9, "Вихід");
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(main);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, None, main, None).0;
        let _ = DestroyMenu(m);
        match id {
            1 => open_settings(),
            2 => set_shown(!shown),
            3 => set_locked(!locked),
            4 => reset_position(),
            9 => quit(),
            _ => {}
        }
    }
}

fn quit() {
    save_window();
    unsafe {
        PostQuitMessage(0);
    }
}

// ---------- commands from the pages ----------

fn command(q: &str) {
    let v = net::param(q, "v").unwrap_or_default();
    let flag = |cur: bool| match v.as_str() {
        "1" | "true" => true,
        "0" | "false" => false,
        _ => !cur,
    };
    match net::param(q, "c").as_deref() {
        Some("settings") => open_settings(),
        Some("caption") => {
            // "rrggbb,rrggbb,0|1": the settings page's background, text and light mode.
            let mut it = v.split(',');
            let mut hex = || it.next().and_then(|x| u32::from_str_radix(x, 16).ok()).filter(|&c| c <= 0xff_ffff);
            if let (Some(bg), Some(fg)) = (hex(), hex()) {
                let light = v.ends_with(",1");
                app(|a| a.caption = Some((bg, fg, light)));
                let _ = std::fs::write(data_dir().join("caption.txt"), &v);
                let set = app(|a| a.set);
                if !set.is_invalid() {
                    caption_colors(set);
                }
            }
        }
        Some("menusize") => {
            if let Ok(h) = v.parse::<i32>() {
                app(|a| a.menu_h = h.clamp(80, 800));
                if unsafe { IsWindowVisible(app(|a| a.menu)).as_bool() } {
                    place_menu();
                }
            }
        }
        Some("menuhide") => hide_menu(),
        Some("tip") => {
            app(|a| a.tip = v.chars().take(127).collect());
            tray_msg(NIM_MODIFY);
        }
        Some("monitor") => {
            if let Ok(i) = v.parse::<usize>() {
                to_monitor(i);
            }
        }
        Some("lock") => set_locked(flag(app(|a| a.locked))),
        Some("show") => set_shown(flag(app(|a| a.shown))),
        Some("resetpos") => reset_position(),
        Some("autostart") => {
            set_autostart(flag(autostart()));
            update_state();
        }
        Some("pergame") => set_per_game(flag(app(|a| a.per_game))),
        Some("forget") => forget_game(&v),
        Some("obsonly") => set_obs_only(flag(app(|a| a.obs_only))),
        Some("nocap") => {
            let on = flag(app(|a| a.nocap));
            app(|a| a.nocap = on);
            apply_nocap();
            save_window();
            update_state();
        }
        Some("hkreset") => {
            app(|a| a.hk = HK_DEFAULT.map(String::from));
            save_hotkeys();
            register_hotkeys();
            update_state();
        }
        Some("lang") if v.len() == 2 && v.bytes().all(|b| b.is_ascii_lowercase()) => {
            app(|a| a.lang = v.clone());
            let _ = std::fs::write(data_dir().join("lang.txt"), &v);
            let set = app(|a| a.set);
            if !set.is_invalid() {
                unsafe {
                    let _ = SetWindowTextW(set, &HSTRING::from(tr("Foldback Chat — налаштування")));
                }
            }
        }
        // Only the app's own pages, never an address from the page.
        Some("open") => {
            let url = match v.as_str() {
                "repo" => REPO.to_string(),
                "releases" => format!("{REPO}/releases/latest"),
                "api" => format!("{REPO}/blob/main/docs/API.md"),
                _ => return,
            };
            unsafe {
                ShellExecuteW(None, w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
            }
        }
        Some("hk") => {
            if let Some(i) = net::param(q, "id").and_then(|s| s.parse::<usize>().ok()).filter(|&i| i < HK_N) {
                // A key another action already uses: the two swap, as nothing may hold one key twice.
                app(|a| {
                    let old = std::mem::replace(&mut a.hk[i], v.clone());
                    if v != "-"
                        && let Some(j) = (0..HK_N).find(|&j| j != i && a.hk[j].eq_ignore_ascii_case(&v))
                    {
                        a.hk[j] = old;
                    }
                });
                save_hotkeys();
                register_hotkeys();
                update_state();
            }
        }
        Some("quit") => quit(),
        _ => {}
    }
}

// ---------- overlay window ----------

fn create_overlay_window(r: RECT) {
    let (locked, shown) = app(|a| (a.locked, a.shown));
    let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
    if locked {
        ex |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
    }
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let Ok(hwnd) = CreateWindowExW(ex, w!("FoldbackChatOverlay"), w!("Foldback Chat"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst.into()), None) else { return };
        if locked {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
        app(|a| a.ov = hwnd);
        if shown {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

fn set_bounds(ctl: &ICoreWebView2Controller, hwnd: HWND) {
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let _ = ctl.SetBounds(rc);
    }
}

fn set_locked(v: bool) {
    let hwnd = app(|a| {
        a.locked = v;
        a.ov
    });
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let f = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0;
        if v { ex |= f } else { ex &= !f }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        if v {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
    passthrough_webview();
    save_window();
    update_state();
}

fn set_shown(v: bool) {
    let (hwnd, ctl) = app(|a| {
        a.shown = v;
        (a.ov, a.ov_ctl.clone())
    });
    unsafe {
        let _ = ShowWindow(hwnd, if v { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if let Some(c) = ctl {
            let _ = c.SetIsVisible(v);
        }
    }
    save_window();
    update_state();
}

/// Back to the default place: the usual one, or the current game's when it has its own.
fn reset_position() {
    move_overlay(default_rect());
    store_rect();
    set_shown(true);
}

/// Visual hosting puts a WebView2 input popup (another process, same rect) under the overlay; it would
/// catch the clicks of a locked overlay, so it is made transparent to the mouse too. Input is never
/// forwarded to the overlay page anyway.
fn passthrough_webview() {
    let (ov, wv) = app(|a| (a.ov, a.ov_wv.clone()));
    let Some(wv) = wv else { return };
    unsafe {
        let mut pid = 0u32;
        if wv.BrowserProcessId(&mut pid).is_err() || pid == 0 {
            return;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(ov, &mut r);
        let mut found: Vec<HWND> = Vec::new();
        let _ = EnumWindows(Some(collect), LPARAM(&mut found as *mut Vec<HWND> as isize));
        for h in found {
            let mut p = 0u32;
            GetWindowThreadProcessId(h, Some(&mut p));
            let mut wr = RECT::default();
            let _ = GetWindowRect(h, &mut wr);
            if p != pid || wr.left != r.left || wr.top != r.top || wr.right != r.right || wr.bottom != r.bottom {
                continue;
            }
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let want = ex | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
            if ex != want {
                SetWindowLongPtrW(h, GWL_EXSTYLE, want as isize);
            }
        }
    }
}

extern "system" fn collect(h: HWND, lp: LPARAM) -> windows::core::BOOL {
    unsafe { (*(lp.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}

fn exec_overlay(js: &str) {
    if let Some(wv) = app(|a| a.ov_wv.clone()) {
        unsafe {
            let _ = wv.ExecuteScript(&HSTRING::from(js), None::<&ICoreWebView2ExecuteScriptCompletedHandler>);
        }
    }
}

// ---------- WebView2 ----------

fn create_env() {
    let data = HSTRING::from(webview_dir().as_os_str());
    let opts = CoreWebView2EnvironmentOptions::default();
    // A hidden chat still feeds the OBS dock and the API: no timer throttling of hidden or covered pages.
    unsafe {
        opts.set_additional_browser_arguments(
            "--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows".to_string(),
        );
    }
    let opts: ICoreWebView2EnvironmentOptions = opts.into();
    let h = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(|res, env| {
        match env.filter(|_| res.is_ok()) {
            Some(env) => {
                app(|a| a.env = Some(env.clone()));
                if create_overlay_view(env).is_err() {
                    fatal("Не вдалося створити вікно чату (WebView2).");
                }
                if app(|a| a.set_pending) {
                    open_settings();
                }
                create_menu();
            }
            None => fatal("Потрібен Microsoft Edge WebView2 Runtime."),
        }
        Ok(())
    }));
    unsafe {
        if CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &data, &opts, &h).is_err() {
            fatal("Потрібен Microsoft Edge WebView2 Runtime.");
        }
    }
}

fn fatal(msg: &'static str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(tr(msg)), w!("Foldback Chat"), MB_ICONERROR);
        PostQuitMessage(1);
    }
}

fn page_settings(wv: &ICoreWebView2) {
    unsafe {
        if let Ok(st) = wv.Settings() {
            let _ = st.SetIsZoomControlEnabled(false);
            let _ = st.SetIsStatusBarEnabled(false);
            #[cfg(not(debug_assertions))]
            {
                let _ = st.SetAreDevToolsEnabled(false);
                let _ = st.SetAreDefaultContextMenusEnabled(false);
                if let Ok(s3) = st.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3>() {
                    let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
                }
            }
        }
    }
}

fn url(page: &str) -> HSTRING {
    HSTRING::from(format!("http://127.0.0.1:{}/{page}", net::PORT))
}

/// Overlay: composition (visual) hosting, so the transparent page shows the game through.
fn create_overlay_view(env: ICoreWebView2Environment) -> windows::core::Result<()> {
    let hwnd = app(|a| a.ov);
    unsafe {
        let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None::<&IUnknown>)?;
        let target = dev.CreateTargetForHwnd(hwnd, true)?;
        let visual = dev.CreateVisual()?;
        target.SetRoot(&visual)?;
        let env3: ICoreWebView2Environment3 = env.cast()?;
        let h = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(move |res, comp| {
            let Some(comp) = comp.filter(|_| res.is_ok()) else {
                fatal("Не вдалося створити вікно чату (WebView2).");
                return Ok(());
            };
            comp.SetRootVisualTarget(&visual)?;
            dev.Commit()?;
            let ctl: ICoreWebView2Controller = comp.cast()?;
            if let Ok(c2) = ctl.cast::<ICoreWebView2Controller2>() {
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 });
            }
            set_bounds(&ctl, hwnd);
            let wv = ctl.CoreWebView2()?;
            page_settings(&wv);
            let shown = app(|a| a.shown);
            let _ = ctl.SetIsVisible(shown);
            wv.Navigate(&url("overlay"))?;
            app(|a| {
                a.ov_ctl = Some(ctl.clone());
                a.ov_wv = Some(wv.clone());
                a.dcomp = Some((dev.clone(), target.clone(), visual.clone()));
            });
            Ok(())
        }));
        env3.CreateCoreWebView2CompositionController(hwnd, &h)
    }
}

fn open_settings() {
    let Some(env) = app(|a| a.env.clone()) else {
        app(|a| a.set_pending = true);
        return;
    };
    app(|a| a.set_pending = false);
    let mut hwnd = app(|a| a.set);
    unsafe {
        if hwnd.is_invalid() {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let sc = GetDpiForWindow(GetDesktopWindow()).max(96) as f64 / 96.0;
            let (w, h) = ((1040.0 * sc) as i32, (780.0 * sc) as i32);
            let title = HSTRING::from(tr("Foldback Chat — налаштування"));
            let Ok(created) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("FoldbackChatSettings"), &title, WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, w, h, None, None, Some(inst.into()), None) else {
                return;
            };
            hwnd = created;
            caption_colors(hwnd);
            app(|a| a.set = hwnd);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    let (ctl, creating) = app(|a| (a.set_ctl.clone(), a.set_creating));
    if let Some(c) = ctl {
        unsafe {
            let _ = c.SetIsVisible(true);
        }
        return;
    }
    if creating {
        return;
    }
    app(|a| a.set_creating = true);
    let h = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, ctl| {
        app(|a| a.set_creating = false);
        let Some(ctl) = ctl.filter(|_| res.is_ok()) else { return Ok(()) };
        if let Ok(c2) = ctl.cast::<ICoreWebView2Controller2>() {
            // The theme's background until the page paints, so opening never flashes another colour.
            let bg = caption().0;
            let _ = unsafe { c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: (bg >> 16) as u8, G: (bg >> 8) as u8, B: bg as u8 }) };
        }
        set_bounds(&ctl, hwnd);
        unsafe {
            let wv = ctl.CoreWebView2()?;
            page_settings(&wv);
            wv.Navigate(&url("settings"))?;
        }
        app(|a| a.set_ctl = Some(ctl));
        Ok(())
    }));
    unsafe {
        let _ = env.CreateCoreWebView2Controller(hwnd, &h);
    }
}

/// The settings theme's title bar colours: set by the page, kept in caption.txt for the next start; «Black hole» before.
fn caption() -> (u32, u32, bool) {
    if let Some(c) = app(|a| a.caption) {
        return c;
    }
    let v = std::fs::read_to_string(data_dir().join("caption.txt")).unwrap_or_default();
    let mut it = v.trim().split(',');
    let mut hex = || it.next().and_then(|x| u32::from_str_radix(x, 16).ok()).filter(|&c| c <= 0xff_ffff);
    let c = match (hex(), hex()) {
        (Some(bg), Some(fg)) => (bg, fg, v.trim().ends_with(",1")),
        _ => (0x0f_0f10, 0xed_edef, false),
    };
    app(|a| a.caption = Some(c));
    c
}

/// Title bar in the page's colours (Windows 11; older systems keep the plain dark or light one).
fn caption_colors(hwnd: HWND) {
    let (bg, fg, light) = caption();
    let bgr = |c: u32| (c & 0xff) << 16 | (c & 0xff00) | (c >> 16 & 0xff);
    unsafe {
        let dark = windows::core::BOOL(!light as i32);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const c_void, 4);
        for (attr, c) in [(DWMWA_CAPTION_COLOR, bgr(bg)), (DWMWA_TEXT_COLOR, bgr(fg)), (DWMWA_BORDER_COLOR, bgr(bg))] {
            let _ = DwmSetWindowAttribute(hwnd, attr, &c as *const u32 as *const c_void, 4);
        }
    }
    if let Some(c2) = app(|a| a.set_ctl.clone()).and_then(|c| c.cast::<ICoreWebView2Controller2>().ok()) {
        let _ = unsafe { c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: (bg >> 16) as u8, G: (bg >> 8) as u8, B: bg as u8 }) };
    }
}

// ---------- tray card ----------

/// The tray card's window and page, hidden until the tray icon is right-clicked.
fn create_menu() {
    let Some(env) = app(|a| a.env.clone()) else { return };
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let Ok(hwnd) = CreateWindowExW(ex, w!("FoldbackChatMenu"), w!("Foldback Chat"), WS_POPUP, 0, 0, 280, 300, None, None, Some(inst.into()), None) else { return };
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as *const c_void, 4);
        app(|a| {
            a.menu = hwnd;
            a.menu_h = 260;
        });
        let h = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, ctl| {
            let Some(ctl) = ctl.filter(|_| res.is_ok()) else { return Ok(()) };
            if let Ok(c2) = ctl.cast::<ICoreWebView2Controller2>() {
                let bg = caption().0;
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: (bg >> 16) as u8, G: (bg >> 8) as u8, B: bg as u8 });
            }
            set_bounds(&ctl, hwnd);
            let _ = ctl.SetIsVisible(false);
            let wv = ctl.CoreWebView2()?;
            page_settings(&wv);
            wv.Navigate(&url("menu"))?;
            app(|a| a.menu_ctl = Some(ctl));
            Ok(())
        }));
        let _ = env.CreateCoreWebView2Controller(hwnd, &h);
    }
}

/// Beside the cursor, inside the work area of its monitor: above and to the left of it when the taskbar is at the
/// bottom right, pushed in from the edges otherwise.
fn place_menu() {
    let (hwnd, at, h_css) = app(|a| (a.menu, a.menu_at, a.menu_h));
    unsafe {
        let mon = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let wa = mi.rcWork;
        let sc = GetDpiForWindow(hwnd).max(96) as f64 / 96.0;
        let (w, h) = ((280.0 * sc) as i32, (h_css as f64 * sc).ceil() as i32);
        let x = (at.x - w).max(wa.left).min(wa.right - w);
        let y = (at.y - h).max(wa.top).min(wa.bottom - h);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
    }
}

fn show_menu() {
    let (hwnd, ctl, bg) = app(|a| (a.menu, a.menu_ctl.clone(), a.caption.map_or(0x0f_0f10, |c| c.0)));
    let Some(ctl) = ctl else { return };
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        app(|a| a.menu_at = pt);
        // The card draws the current state and reports its height (menusize), which places the window again.
        if let Ok(wv) = ctl.CoreWebView2() {
            let _ = wv.ExecuteScript(w!("window.fcMenu&&fcMenu()"), None::<&ICoreWebView2ExecuteScriptCompletedHandler>);
        }
        if let Ok(c2) = ctl.cast::<ICoreWebView2Controller2>() {
            let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: (bg >> 16) as u8, G: (bg >> 8) as u8, B: bg as u8 });
        }
        place_menu();
        let _ = ShowWindow(hwnd, SW_SHOW);
        // The tray click gives this app the right to take the foreground: the card gets the keys (Esc) and
        // closes when it loses activation.
        let _ = SetForegroundWindow(hwnd);
        let _ = ctl.SetIsVisible(true);
        let _ = ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    }
}

fn hide_menu() {
    let (hwnd, ctl) = app(|a| (a.menu, a.menu_ctl.clone()));
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        if let Some(c) = ctl {
            let _ = c.SetIsVisible(false);
        }
    }
}

extern "system" fn menu_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // A click anywhere else (another window, the desktop, the taskbar) closes the card.
            WM_ACTIVATE if (wp.0 & 0xffff) as u32 == WA_INACTIVE => {
                hide_menu();
                LRESULT(0)
            }
            WM_SIZE => {
                if let Some(c) = app(|a| a.menu_ctl.clone()) {
                    set_bounds(&c, hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                hide_menu();
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Hidden, not destroyed: opens instantly next time.
fn hide_settings() {
    let (hwnd, ctl) = app(|a| (a.set, a.set_ctl.clone()));
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        if let Some(c) = ctl {
            let _ = c.SetIsVisible(false);
        }
    }
}

/// The settings key: closes the settings when they are in front, otherwise opens them or brings them forward.
fn toggle_settings() {
    let hwnd = app(|a| a.set);
    unsafe {
        if !hwnd.is_invalid() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            hide_settings();
        } else {
            open_settings();
        }
    }
}

// ---------- window procedures ----------

extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY => {
                match (lp.0 & 0xffff) as u32 {
                    WM_LBUTTONUP => {
                        let s = app(|a| a.shown);
                        set_shown(!s);
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_HOTKEY => {
                match wp.0 {
                    1 => set_shown(!app(|a| a.shown)),
                    2 => set_locked(!app(|a| a.locked)),
                    3 => toggle_settings(),
                    4 => peek(),
                    5 => exec_overlay("window.fcKey&&fcKey('mute')"),
                    6 => exec_overlay("window.fcKey&&fcKey('clear')"),
                    7 => exec_overlay("window.fcKey&&fcKey('unfeature')"),
                    8 => exec_overlay("window.fcKey&&fcKey('hush')"),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CMD => {
                if wp.0 != CMD_TOKEN.load(Ordering::Relaxed) as usize {
                    return LRESULT(0);
                }
                let q = Box::from_raw(lp.0 as *mut String);
                command(&q);
                LRESULT(0)
            }
            WM_OPEN => {
                open_settings();
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_TOP => {
                follow_obs();
                // Games in borderless windows can climb above; keep the chat on top.
                let (ov, shown) = app(|a| (a.ov, a.shown));
                if shown {
                    let _ = SetWindowPos(ov, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                    follow_game();
                    passthrough_webview();
                    fullscreen_tip();
                }
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_PEEK => {
                let _ = KillTimer(Some(hwnd), TIMER_PEEK);
                let (ov, ctl, shown) = app(|a| (a.ov, a.ov_ctl.clone(), a.shown));
                if !shown {
                    let _ = ShowWindow(ov, SW_HIDE);
                    if let Some(c) = ctl {
                        let _ = c.SetIsVisible(false);
                    }
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                // Light / dark mode or the accent changed: the tray icon, and «Same as Windows» on the pages (/state).
                if lp.0 != 0 && PCWSTR(lp.0 as *const u16).to_string().is_ok_and(|s| s == "ImmersiveColorSet") {
                    tray_theme();
                    update_state();
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            m if m != 0 && m == app(|a| a.taskbar_msg) => {
                tray(true);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => {
                if app(|a| a.locked) {
                    return LRESULT(HTTRANSPARENT as isize);
                }
                // Unlocked: drag anywhere, resize at the edges.
                let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let b = (10 * GetDpiForWindow(hwnd).max(96) / 96) as i32;
                let (l, t, rt, bm) = (x < r.left + b, y < r.top + b, x >= r.right - b, y >= r.bottom - b);
                let ht = match (l, t, rt, bm) {
                    (true, true, _, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, _, true, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, _, true, _) => HTRIGHT,
                    (_, true, _, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => HTCAPTION,
                };
                LRESULT(ht as isize)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // Unlocked: the wheel scrolls the chat history (input is not forwarded to the page itself).
            WM_MOUSEWHEEL => {
                if !app(|a| a.locked) {
                    exec_overlay(&format!("window.fcWheel&&fcWheel({})", (wp.0 >> 16) as u16 as i16));
                }
                LRESULT(0)
            }
            // Resizing by hand: the page renders a frame or two after the window changes, so a live resize
            // stretches or clips it. Instead an outline follows the drag and the window takes the size at the end.
            WM_SIZING => {
                let r = *(lp.0 as *const RECT);
                app(|a| {
                    a.sizing = true;
                    a.size_to = r;
                });
                show_frame(r);
                LRESULT(1)
            }
            // The page gets its new size before the window changes, not one message later. The window has no
            // frame: client = window.
            WM_WINDOWPOSCHANGING => {
                let wp_ = &mut *(lp.0 as *mut WINDOWPOS);
                if !wp_.flags.contains(SWP_NOSIZE) {
                    if app(|a| a.sizing) {
                        wp_.flags |= SWP_NOSIZE | SWP_NOMOVE;
                    } else if wp_.cx > 0
                        && wp_.cy > 0
                        && let Some(c) = app(|a| a.ov_ctl.clone())
                    {
                        let _ = c.SetBounds(RECT { left: 0, top: 0, right: wp_.cx, bottom: wp_.cy });
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_MOVE => {
                if let Some(c) = app(|a| a.ov_ctl.clone()) {
                    let _ = c.NotifyParentWindowPositionChanged();
                }
                LRESULT(0)
            }
            WM_SIZE => {
                if let Some(c) = app(|a| a.ov_ctl.clone()) {
                    set_bounds(&c, hwnd);
                }
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                if app(|a| std::mem::take(&mut a.sizing)) {
                    hide_frame();
                    move_overlay(app(|a| a.size_to));
                }
                store_rect();
                passthrough_webview();
                LRESULT(0)
            }
            // Dragged by hand onto a monitor with another scaling: Windows' suggested rect. A place the app set
            // itself is exact already and stays as it is.
            WM_DPICHANGED => {
                if !PLACING.load(Ordering::Relaxed) {
                    let r = &*(lp.0 as *const RECT);
                    let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let mi = &mut *(lp.0 as *mut MINMAXINFO);
                mi.ptMinTrackSize = POINT { x: 200, y: 160 };
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Outline shown while the chat is resized by hand: a click-through topmost window, magenta keyed out.
fn show_frame(r: RECT) {
    let mut f = app(|a| a.frame);
    unsafe {
        if f.is_invalid() {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let Ok(h) = CreateWindowExW(ex, w!("FoldbackChatFrame"), w!(""), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst.into()), None) else { return };
            let _ = SetLayeredWindowAttributes(h, COLORREF(0x00ff_00ff), 0, LWA_COLORKEY);
            app(|a| a.frame = h);
            f = h;
        }
        let _ = SetWindowPos(f, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(f), None, false);
    }
}

fn hide_frame() {
    let f = app(|a| a.frame);
    if !f.is_invalid() {
        unsafe {
            let _ = ShowWindow(f, SW_HIDE);
        }
    }
}

extern "system" fn frame_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let key = CreateSolidBrush(COLORREF(0x00ff_00ff));
                FillRect(dc, &rc, key);
                let line = CreateSolidBrush(COLORREF(0x00e8_e8e8));
                for i in 0..(2 * GetDpiForWindow(hwnd).max(96) / 96) as i32 {
                    FrameRect(dc, &RECT { left: rc.left + i, top: rc.top + i, right: rc.right - i, bottom: rc.bottom - i }, line);
                }
                let _ = DeleteObject(HGDIOBJ(key.0));
                let _ = DeleteObject(HGDIOBJ(line.0));
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

extern "system" fn settings_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_SIZE => {
                if let Some(c) = app(|a| a.set_ctl.clone()) {
                    set_bounds(&c, hwnd);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                hide_settings();
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let mi = &mut *(lp.0 as *mut MINMAXINFO);
                mi.ptMinTrackSize = POINT { x: 720, y: 520 };
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Monitors in Windows order: handle, whole rect, primary.
fn monitors() -> Vec<(HMONITOR, RECT, bool)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            if GetMonitorInfoW(m, &mut mi).as_bool() {
                (*(lp.0 as *mut Vec<(HMONITOR, RECT, bool)>)).push((m, mi.rcMonitor, mi.dwFlags & MONITORINFOF_PRIMARY != 0));
            }
        }
        true.into()
    }
    let mut v: Vec<(HMONITOR, RECT, bool)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Moves the chat to monitor `i`, at the same place relative to the monitor; the size stays, clamped to fit.
fn to_monitor(i: usize) {
    let Some(&(_, to, _)) = monitors().get(i) else { return };
    let hwnd = app(|a| a.ov);
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let from = monitor_rect(hwnd);
    let (w, h) = ((r.right - r.left).min(to.right - to.left), (r.bottom - r.top).min(to.bottom - to.top));
    let place = |pos: i32, lo: i32, span: i32, to_lo: i32, to_span: i32, size: i32| {
        let f = if span > size { (pos - lo) as f64 / (span - size) as f64 } else { 0.0 };
        to_lo + (f.clamp(0.0, 1.0) * (to_span - size) as f64).round() as i32
    };
    let left = place(r.left, from.left, from.right - from.left, to.left, to.right - to.left, w);
    let top = place(r.top, from.top, from.bottom - from.top, to.top, to.bottom - to.top, h);
    move_overlay(RECT { left, top, right: left + w, bottom: top + h });
    store_rect();
    update_state();
}

fn monitor_rect(hwnd: HWND) -> RECT {
    unsafe {
        let m = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        mi.rcMonitor
    }
}
