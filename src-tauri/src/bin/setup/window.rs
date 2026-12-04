use anyhow::{Context, Result, ensure};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io::{Cursor, Error as IoError},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use tia_launcher::{
    installer::{self, InstallRequest, LANGUAGES, SetupConfig},
    paths,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        LibraryLoader::GetModuleHandleW,
        Threading::{OpenProcess, WaitForSingleObject},
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETLIMITTEXT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        HiDpi::GetDpiForSystem,
        Input::KeyboardAndMouse::{EnableWindow, SetFocus},
        Shell::{
            BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
            SHGetPathFromIDListW, ShellExecuteW,
        },
        WindowsAndMessaging::*,
    },
};

const WIDTH: i32 = 774;
const HEIGHT: i32 = 506;
const DARK: u32 = 0x231a1c;
const LIGHT: u32 = 0xf8f6f8;
const ACCENT: u32 = 0xffb9dc;
const PRIMARY: u16 = 101;
const CANCEL: u16 = 102;
const LANGUAGE: u16 = 103;
const DIRECTORY: u16 = 104;
const BROWSE: u16 = 105;
const AGREEMENT: u16 = 106;
const TERMS: u16 = 107;
const PRIVACY: u16 = 108;
const REMOVE_GAMES: u16 = 109;
const TIMER: usize = 1;
const INSTALL_ART: &[u8] = include_bytes!("../../../../src/renderer/src/installer/librarys.webp");
const UNINSTALL_ART: &[u8] =
    include_bytes!("../../../../src/renderer/src/installer/moonlit-shadows.webp");
const LANGUAGE_LABELS: &[&str] = &[
    "English",
    "Indonesia",
    "简体中文",
    "한국어",
    "日本語",
    "Basa Jawa",
];

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Language,
    Confirm,
    Working,
    Complete,
    Failed,
}

struct Artwork {
    width: i32,
    height: i32,
    pixels: Vec<[u8; 4]>,
}

impl Artwork {
    fn decode(source: &[u8]) -> Result<Self> {
        let mut reader = image_webp::WebPDecoder::new(Cursor::new(source))?;
        let (width, height) = reader.dimensions();
        let mut rgb = vec![
            0;
            reader
                .output_buffer_size()
                .context("Invalid setup artwork")?
        ];
        reader.read_image(&mut rgb)?;
        let channels = if reader.has_alpha() { 4 } else { 3 };
        let pixels = rgb
            .chunks_exact(channels)
            .map(|p| [p[2], p[1], p[0], 0])
            .collect();
        Ok(Self {
            width: width as i32,
            height: height as i32,
            pixels,
        })
    }

    unsafe fn draw(&self, dc: HDC, width: i32, height: i32) {
        let source_height = (self.width * height / width).min(self.height);
        let source_width = (self.height * width / height).min(self.width);
        let bitmap = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.width,
                biHeight: -self.height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            SetStretchBltMode(dc, HALFTONE);
            StretchDIBits(
                dc,
                0,
                0,
                width,
                height,
                (self.width - source_width) / 2,
                (self.height - source_height) / 2,
                source_width,
                source_height,
                self.pixels.as_ptr().cast(),
                &bitmap,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}

struct Window {
    directory: PathBuf,
    config: SetupConfig,
    parent: HANDLE,
    language: Cell<usize>,
    page: Cell<Page>,
    controls: RefCell<Vec<HWND>>,
    path: Cell<HWND>,
    space: Cell<HWND>,
    primary: Cell<HWND>,
    dpi: i32,
    font: HFONT,
    title_font: HFONT,
    panel: HBRUSH,
    art: Artwork,
    translations: HashMap<String, [String; 5]>,
    started: Cell<u64>,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.parent);
            DeleteObject(self.font);
            DeleteObject(self.title_font);
            DeleteObject(self.panel);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn free_space(path: &str) -> Option<u64> {
    if installer::validate_install_path(path).is_err() {
        return None;
    }
    let drive = wide(&path[..3]);
    let mut available = 0;
    (unsafe { GetDiskFreeSpaceExW(drive.as_ptr(), &mut available, null_mut(), null_mut()) } != 0)
        .then_some(available)
}

fn size(bytes: u64) -> String {
    if bytes >= (1 << 30) {
        format!("{:.2} GB", bytes as f64 / (1 << 30) as f64)
    } else {
        format!("{} MB", bytes.div_ceil(1 << 20))
    }
}

fn text(hwnd: HWND) -> String {
    let mut buffer = vec![0; unsafe { GetWindowTextLengthW(hwnd) } as usize + 1];
    let read = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..read as usize])
}

fn choose_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    let title = wide(title);
    let mut name = [0u16; 260];
    let info = BROWSEINFOW {
        hwndOwner: owner,
        pszDisplayName: name.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    unsafe {
        let initialized = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        if !initialized {
            return None;
        }
        let item = SHBrowseForFolderW(&info);
        let mut folder = [0u16; 260];
        let selected = !item.is_null() && SHGetPathFromIDListW(item, folder.as_mut_ptr()) != 0;
        CoTaskMemFree(item.cast());
        CoUninitialize();
        selected.then(|| {
            use std::os::windows::ffi::OsStringExt;
            let end = folder
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(folder.len());
            PathBuf::from(std::ffi::OsString::from_wide(&folder[..end]))
        })
    }
}

impl Window {
    fn tr<'a>(&'a self, label: &'a str) -> &'a str {
        self.language
            .get()
            .checked_sub(1)
            .and_then(|index| {
                self.translations
                    .get(label)
                    .map(|words| words[index].as_str())
            })
            .filter(|word| !word.is_empty())
            .unwrap_or(label)
    }

    fn px(&self, unit: i32) -> i32 {
        (unit * self.dpi + 48) / 96
    }

    fn put(
        &self,
        owner: HWND,
        class: *const u16,
        label: &str,
        style: u32,
        id: u16,
        rect: [i32; 4],
    ) -> HWND {
        let [x, y, w, h] = rect.map(|value| self.px(value));
        let handle = unsafe {
            CreateWindowExW(
                0,
                class,
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y,
                w,
                h,
                owner,
                id as usize as _,
                null_mut(),
                null(),
            )
        };
        if !handle.is_null() {
            self.controls.borrow_mut().push(handle);
            unsafe { SendMessageW(handle, WM_SETFONT, self.font as usize, 1) };
        }
        handle
    }

    fn label(&self, owner: HWND, value: &str, rect: [i32; 4]) -> HWND {
        self.put(owner, windows_sys::w!("STATIC"), value, 0, 0, rect)
    }

    fn button(&self, owner: HWND, id: u16, value: &str, rect: [i32; 4]) -> HWND {
        self.put(
            owner,
            windows_sys::w!("BUTTON"),
            value,
            WS_TABSTOP | BS_OWNERDRAW as u32,
            id,
            rect,
        )
    }

    fn checkbox(&self, owner: HWND, id: u16, title: &str, rect: [i32; 4]) {
        self.put(
            owner,
            windows_sys::w!("BUTTON"),
            self.tr(title),
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            id,
            rect,
        );
    }

    fn checked(&self, owner: HWND, id: u16) -> bool {
        unsafe { SendDlgItemMessageW(owner, id as i32, BM_GETCHECK, 0, 0) == 1 }
    }

    fn set_label(&self, handle: HWND, value: &str) {
        if !handle.is_null() {
            unsafe { SetWindowTextW(handle, wide(value).as_ptr()) };
        }
    }

    fn render(&self, hwnd: HWND) {
        let previous = self.controls.take();
        self.path.set(null_mut());
        self.space.set(null_mut());
        self.primary.set(null_mut());
        for control in previous {
            unsafe { DestroyWindow(control) };
        }
        let uninstall = self.config.uninstall;
        let title = match self.page.get() {
            Page::Language => self.tr("Select a language to install").into(),
            Page::Confirm if uninstall => self.tr("Uninstall Tia Launcher?").into(),
            Page::Confirm if self.config.existing => self
                .tr("A new launcher version ({version}) is available.")
                .replace("{version}", &self.config.version),
            Page::Confirm => self.tr("Install path").into(),
            Page::Working if uninstall => self.tr("Uninstalling Tia Launcher…").into(),
            Page::Working => self.tr("Installing Tia Launcher…").into(),
            Page::Complete if uninstall => self.tr("Uninstallation complete").into(),
            Page::Complete => self.tr("Installation complete").into(),
            Page::Failed if uninstall => self
                .tr("Uninstallation did not finish. Close this window and try again.")
                .into(),
            Page::Failed => self
                .tr("Installation did not finish. Close this window and run the installer again.")
                .into(),
        };
        let heading = self.label(hwnd, &title, [30, 284, 714, 58]);
        unsafe { SendMessageW(heading, WM_SETFONT, self.title_font as usize, 1) };
        let primary = match self.page.get() {
            Page::Language => {
                let combo = self.put(
                    hwnd,
                    windows_sys::w!("COMBOBOX"),
                    "",
                    WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                    LANGUAGE,
                    [30, 350, 320, 180],
                );
                for label in LANGUAGE_LABELS {
                    let value = wide(label);
                    unsafe { SendMessageW(combo, CB_ADDSTRING, 0, value.as_ptr() as isize) };
                }
                unsafe { SendMessageW(combo, CB_SETCURSEL, self.language.get(), 0) };
                self.tr("Continue")
            }
            Page::Confirm if uninstall => {
                self.checkbox(
                    hwnd,
                    REMOVE_GAMES,
                    "Also delete game files",
                    [30, 350, 690, 30],
                );
                self.button(hwnd, CANCEL, self.tr("Cancel"), [594, 445, 150, 40]);
                self.tr("Uninstall")
            }
            Page::Confirm if self.config.existing => {
                self.label(
                    hwnd,
                    self.tr("Your existing installation folder will be kept."),
                    [30, 350, 714, 32],
                );
                self.tr("Update now")
            }
            Page::Confirm => {
                let edit = self.put(
                    hwnd,
                    windows_sys::w!("EDIT"),
                    &self.config.directory,
                    WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                    DIRECTORY,
                    [30, 349, 566, 30],
                );
                self.path.set(edit);
                unsafe { SendMessageW(edit, EM_SETLIMITTEXT, 239, 0) };
                self.button(hwnd, BROWSE, self.tr("Browse"), [610, 345, 134, 38]);
                self.space.set(self.label(hwnd, "", [30, 385, 714, 24]));
                self.checkbox(
                    hwnd,
                    AGREEMENT,
                    "I agree to the Terms of Service and acknowledge the Privacy Policy.",
                    [30, 414, 714, 28],
                );
                self.button(hwnd, TERMS, self.tr("Terms of Service"), [30, 450, 155, 32]);
                self.button(
                    hwnd,
                    PRIVACY,
                    self.tr("Privacy Policy"),
                    [193, 450, 155, 32],
                );
                self.tr("Install")
            }
            Page::Working => {
                unsafe { InvalidateRect(hwnd, null(), 1) };
                return;
            }
            Page::Complete if !uninstall => self.tr("Launch"),
            Page::Complete | Page::Failed => self.tr("Close"),
        };
        let place = if uninstall && self.page.get() == Page::Confirm {
            [434, 445, 150, 40]
        } else {
            [574, 445, 170, 40]
        };
        let button = self.button(hwnd, PRIMARY, primary, place);
        self.primary.set(button);
        self.update_space(hwnd);
        let focus = match self.page.get() {
            Page::Language => unsafe { GetDlgItem(hwnd, LANGUAGE as i32) },
            Page::Confirm if !uninstall && !self.config.existing => self.path.get(),
            _ => button,
        };
        unsafe {
            SetFocus(focus);
            InvalidateRect(hwnd, null(), 1);
        }
    }

    fn update_space(&self, hwnd: HWND) {
        if self.path.get().is_null() || self.primary.get().is_null() {
            return;
        }
        let directory = text(self.path.get());
        let available = free_space(&directory);
        let mut note = format!(
            "{}: {}",
            self.tr("Required space"),
            size(self.config.required_bytes)
        );
        if let Some(available) = available {
            note.push_str(&format!(
                "   •   {}: {}",
                self.tr("Free space"),
                size(available)
            ));
        }
        self.set_label(self.space.get(), &note);
        let enabled = self.checked(hwnd, AGREEMENT)
            && installer::validate_install_path(&directory).is_ok()
            && available.is_none_or(|free| free >= self.config.required_bytes);
        unsafe { EnableWindow(self.primary.get(), enabled as i32) };
    }

    fn write_request(&self, data: &[u8]) -> Result<()> {
        let pending = self.directory.join("request.pending");
        std::fs::write(&pending, data)?;
        paths::replace(&pending, &self.directory.join("request.ini"))?;
        Ok(())
    }

    fn close(&self, hwnd: HWND, launch: bool) -> Result<()> {
        if self.page.get() != Page::Working {
            let action = if launch { "launch" } else { "cancel" };
            let sent = self.write_request(&installer::encode_ini(&[("Action", action)])?);
            if launch {
                sent?;
            }
            unsafe { DestroyWindow(hwnd) };
        }
        Ok(())
    }

    fn activate(&self, hwnd: HWND, id: u16) -> Result<()> {
        match (self.page.get(), id) {
            (Page::Language, PRIMARY) => {
                self.page.set(Page::Confirm);
                self.render(hwnd);
            }
            (Page::Confirm, PRIMARY) => {
                let directory = if self.path.get().is_null() {
                    self.config.directory.clone()
                } else {
                    text(self.path.get())
                };
                let language = LANGUAGES[self.language.get()].into();
                let available = free_space(&directory);
                let request = InstallRequest {
                    directory,
                    language,
                };
                let data = self.config.request(
                    &request,
                    self.checked(hwnd, AGREEMENT),
                    self.checked(hwnd, REMOVE_GAMES),
                    available,
                )?;
                self.write_request(&data)?;
                self.started.set(0);
                self.page.set(Page::Working);
                self.render(hwnd);
            }
            (Page::Complete | Page::Failed, PRIMARY) => self.close(
                hwnd,
                self.page.get() == Page::Complete && !self.config.uninstall,
            )?,
            (Page::Confirm, CANCEL) => self.close(hwnd, false)?,
            (Page::Confirm, BROWSE) => {
                if let Some(mut chosen) = choose_folder(hwnd, self.tr("Install path")) {
                    if !chosen
                        .file_name()
                        .is_some_and(|name| name.eq_ignore_ascii_case("Tia Launcher"))
                    {
                        chosen.push("Tia Launcher");
                    }
                    self.set_label(self.path.get(), &chosen.to_string_lossy());
                }
            }
            (Page::Confirm, TERMS | PRIVACY) => {
                let url = if id == TERMS {
                    installer::TERMS_URL
                } else {
                    installer::PRIVACY_URL
                };
                let result = unsafe {
                    ShellExecuteW(
                        hwnd,
                        wide("open").as_ptr(),
                        wide(url).as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    )
                };
                ensure!(result as usize > 32, "Could not open this link.");
            }
            _ => {}
        }
        Ok(())
    }

    fn timer(&self, hwnd: HWND) {
        let phase = std::fs::read(self.directory.join("state.ini"))
            .ok()
            .and_then(|bytes| installer::decode_ini(&bytes).ok())
            .and_then(|mut values| values.remove("Phase"));
        let next = match (self.page.get(), phase.as_deref()) {
            (Page::Working, Some("complete")) => Page::Complete,
            (Page::Working, Some("failed")) => Page::Failed,
            (Page::Working | Page::Language | Page::Confirm, _)
                if unsafe { WaitForSingleObject(self.parent, 0) } != 258 =>
            {
                Page::Failed
            }
            (current, _) => current,
        };
        if self.page.replace(next) != next {
            self.render(hwnd);
        }
        if next == Page::Working {
            self.started.set(self.started.get() + 1);
            let bar = RECT {
                left: self.px(30),
                top: self.px(370),
                right: self.px(744),
                bottom: self.px(380),
            };
            unsafe { InvalidateRect(hwnd, &bar, 0) };
        }
    }
}

unsafe fn paint_button(window: &Window, item: &DRAWITEMSTRUCT) {
    unsafe {
        let rect = item.rcItem;
        let accent =
            item.CtlID == PRIMARY as u32 && !window.config.uninstall || item.CtlID == CANCEL as u32;
        let fill = if item.itemState & ODS_DISABLED != 0 {
            0x58505a
        } else if item.itemState & ODS_SELECTED != 0 {
            0xbf91a9
        } else if accent {
            ACCENT
        } else {
            0xe4dbe8
        };
        SetDCBrushColor(item.hDC, fill);
        FillRect(item.hDC, &rect, GetStockObject(DC_BRUSH));
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(
            item.hDC,
            if item.itemState & ODS_DISABLED != 0 {
                LIGHT
            } else {
                DARK
            },
        );
        let id = item.CtlID as u16;
        let check = id == PRIMARY && matches!(window.page.get(), Page::Language | Page::Confirm);
        let has_icon = check || id == CANCEL;
        let mut label = rect;
        if has_icon {
            label.right -= window.px(20);
            let x = rect.right - window.px(24);
            let y = (rect.top + rect.bottom) / 2;
            let unit = window.px(4);
            let color = if item.itemState & ODS_DISABLED != 0 {
                LIGHT
            } else {
                DARK
            };
            let pen = CreatePen(PS_SOLID, window.px(2), color);
            if !pen.is_null() {
                let previous = SelectObject(item.hDC, pen);
                if check {
                    MoveToEx(item.hDC, x - unit, y, null_mut());
                    LineTo(item.hDC, x - 1, y + unit);
                    LineTo(item.hDC, x + unit + 2, y - unit);
                } else {
                    MoveToEx(item.hDC, x - unit, y - unit, null_mut());
                    LineTo(item.hDC, x + unit, y + unit);
                    MoveToEx(item.hDC, x + unit, y - unit, null_mut());
                    LineTo(item.hDC, x - unit, y + unit);
                }
                SelectObject(item.hDC, previous);
                DeleteObject(pen);
            }
        }
        DrawTextW(
            item.hDC,
            wide(&text(item.hwndItem)).as_ptr(),
            -1,
            &mut label,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if item.itemState & ODS_FOCUS != 0 {
            let mut focus = rect;
            InflateRect(&mut focus, -3, -3);
            DrawFocusRect(item.hDC, &focus);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let Some(window) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref()
        else {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        };
        match message {
            WM_CREATE => {
                window.render(hwnd);
                if SetTimer(hwnd, TIMER, 100, None) == 0 {
                    return -1;
                }
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut bounds = RECT::default();
                GetClientRect(hwnd, &mut bounds);
                if paint.rcPaint.top < window.px(262) {
                    window.art.draw(dc, bounds.right, window.px(262));
                }
                if paint.rcPaint.bottom > window.px(262) {
                    bounds.top = window.px(262);
                    FillRect(dc, &bounds, window.panel);
                }
                if window.page.get() == Page::Working {
                    let top = window.px(370);
                    let bottom = window.px(380);
                    SetDCBrushColor(dc, 0x554952);
                    FillRect(
                        dc,
                        &RECT {
                            left: window.px(30),
                            top,
                            right: window.px(744),
                            bottom,
                        },
                        GetStockObject(DC_BRUSH),
                    );
                    let left = 30 + (window.started.get() % 58 * 10) as i32;
                    SetDCBrushColor(dc, ACCENT);
                    FillRect(
                        dc,
                        &RECT {
                            left: window.px(left),
                            top,
                            right: window.px(left + 140),
                            bottom,
                        },
                        GetStockObject(DC_BRUSH),
                    );
                }
                EndPaint(hwnd, &paint);
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                SetTextColor(wparam as HDC, LIGHT);
                SetBkColor(wparam as HDC, DARK);
                return window.panel as isize;
            }
            WM_DRAWITEM => {
                paint_button(window, &*(lparam as *const DRAWITEMSTRUCT));
                return 1;
            }
            WM_COMMAND => {
                let id = wparam as u16;
                let event = (wparam >> 16) as u16 as u32;
                if id == LANGUAGE && event == CBN_SELCHANGE as u32 {
                    let index = SendMessageW(lparam as HWND, CB_GETCURSEL, 0, 0) as usize;
                    if index < LANGUAGES.len() {
                        window.language.set(index);
                        let heading = window.controls.borrow().first().copied();
                        if let Some(heading) = heading {
                            window.set_label(heading, window.tr("Select a language to install"));
                        }
                        window.set_label(window.primary.get(), window.tr("Continue"));
                        InvalidateRect(window.primary.get(), null(), 1);
                    }
                } else if id == DIRECTORY || id == AGREEMENT {
                    window.update_space(hwnd);
                } else if event == BN_CLICKED
                    && let Err(error) = window.activate(hwnd, id)
                {
                    MessageBoxW(
                        hwnd,
                        wide(&format!("{error:#}")).as_ptr(),
                        wide("Tia Launcher").as_ptr(),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
            WM_TIMER => window.timer(hwnd),
            WM_CLOSE => {
                let ready = matches!(window.page.get(), Page::Language | Page::Confirm);
                if !ready
                    || window.config.uninstall
                    || MessageBoxW(
                        hwnd,
                        wide(window.tr("Cancel installation?")).as_ptr(),
                        wide("Tia Launcher").as_ptr(),
                        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) == IDYES
                {
                    if let Err(error) = window.close(hwnd, false) {
                        MessageBoxW(
                            hwnd,
                            wide(&format!("{error:#}")).as_ptr(),
                            wide("Tia Launcher").as_ptr(),
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                }
            }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        0
    }
}

pub fn run(directory: &Path, config: SetupConfig) -> Result<()> {
    let art = Artwork::decode(if config.uninstall {
        UNINSTALL_ART
    } else {
        INSTALL_ART
    })?;
    let translations = serde_json::from_str(include_str!("messages.json"))?;
    unsafe {
        SetProcessDPIAware();
        let mut work = RECT::default();
        let has_work_area =
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0;
        let dpi = GetDpiForSystem().max(96) as i32;
        let dpi = if has_work_area {
            dpi.min(
                ((work.right - work.left - 24) * 96 / WIDTH)
                    .min((work.bottom - work.top - 48) * 96 / HEIGHT)
                    .max(48),
            )
        } else {
            dpi
        };
        let font = |size: i32, weight: i32| {
            CreateFontW(
                -size * dpi / 96,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32,
                wide("Segoe UI").as_ptr(),
            )
        };
        let parent = OpenProcess(0x00100000, 0, config.parent);
        ensure!(!parent.is_null(), "The installer process is unavailable");
        let page = if config.existing || config.uninstall {
            Page::Confirm
        } else {
            Page::Language
        };
        let language = LANGUAGES
            .iter()
            .position(|&code| code == config.language)
            .unwrap_or(0);
        let window = Window {
            config,
            parent,
            art,
            translations,
            language: Cell::new(language),
            directory: directory.to_owned(),
            page: Cell::new(page),
            controls: RefCell::new(Vec::new()),
            path: Cell::new(null_mut()),
            space: Cell::new(null_mut()),
            primary: Cell::new(null_mut()),
            dpi,
            font: font(16, 400),
            title_font: font(24, 600),
            panel: CreateSolidBrush(DARK),
            started: Cell::new(0),
        };
        let class = wide("TiaSetupWindow");
        let instance = GetModuleHandleW(null());
        let definition = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&definition) == 0 {
            return Err(IoError::last_os_error()).context("Could not register the setup window");
        }
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let ex_style = WS_EX_CONTROLPARENT;
        let mut area = RECT {
            left: 0,
            top: 0,
            right: window.px(WIDTH),
            bottom: window.px(HEIGHT),
        };
        AdjustWindowRectEx(&mut area, style, 0, ex_style);
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let x = work.left + ((work.right - work.left - width) / 2).max(0);
        let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
        let title = wide(if window.config.uninstall {
            "Tia Launcher Uninstall"
        } else {
            "Tia Launcher Setup"
        });
        let hwnd = CreateWindowExW(
            ex_style,
            class.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            (&window as *const Window).cast(),
        );
        if hwnd.is_null() {
            return Err(IoError::last_os_error()).context("Could not create the setup window");
        }
        let ready = installer::encode_ini(&[("PID", &std::process::id().to_string())])?;
        let pending = directory.join("ui.pending");
        std::fs::write(&pending, ready)?;
        paths::replace(&pending, &directory.join("ui.ini"))?;
        ShowWindow(hwnd, SW_SHOWNORMAL);
        let mut event = MSG::default();
        loop {
            match GetMessageW(&mut event, null_mut(), 0, 0) {
                0 => break,
                -1 => {
                    return Err(IoError::last_os_error()).context("The setup message loop failed");
                }
                _ if IsDialogMessageW(hwnd, &event) != 0 => {}
                _ => {
                    TranslateMessage(&event);
                    DispatchMessageW(&event);
                }
            }
        }
    }
    Ok(())
}
