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
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::*,
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        LibraryLoader::GetModuleHandleW,
        Threading::{OpenProcess, WaitForSingleObject},
    },
    UI::{
        Controls::{
            DRAWITEMSTRUCT, EM_SETLIMITTEXT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_FOCUS,
            ODS_SELECTED, ODT_MENU,
        },
        HiDpi::GetDpiForSystem,
        Input::KeyboardAndMouse::{EnableWindow, SetFocus},
        Shell::{
            BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
            SHGetPathFromIDListW, ShellExecuteW,
        },
        WindowsAndMessaging::*,
    },
};

const SS_CENTER: u32 = 1;
const SS_RIGHT: u32 = 2;

const WIDTH: i32 = 774;
const HEIGHT: i32 = 506;
const DARK: u32 = 0x171717;
const PANEL: u32 = 0x1f1f1f;
const FIELD: u32 = 0x303034;
const LIGHT: u32 = 0xf8f6f8;
const ACCENT: u32 = 0x42e5ff;
const PRIMARY: u16 = 101;
const CANCEL: u16 = 102;
const LANGUAGE: u16 = 103;
const LANGUAGE_WIDTH: i32 = WIDTH - 72;
const LANGUAGE_ITEM_HEIGHT: i32 = 34;
const DIRECTORY: u16 = 104;
const BROWSE: u16 = 105;
const AGREEMENT: u16 = 106;
const TERMS: u16 = 107;
const PRIVACY: u16 = 108;
const REMOVE_GAMES: u16 = 109;
const MINIMIZE: u16 = 110;
const CLOSE: u16 = 111;
const TIMER: usize = 1;
const INSTALL_ART: &[u8] = include_bytes!("../../../src/renderer/src/installer/librarys.webp");
const UNINSTALL_ART: &[u8] =
    include_bytes!("../../../src/renderer/src/installer/moonlit-shadows.webp");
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
    fn decode(source: &[u8], uninstall: bool) -> Result<Self> {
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
        let source_width = (height as usize * WIDTH as usize / HEIGHT as usize).min(width as usize);
        let source_height =
            (width as usize * HEIGHT as usize / WIDTH as usize).min(height as usize);
        let left = (width as usize - source_width) / 2;
        let top = (height as usize - source_height) / 2;
        let mut pixels = Vec::with_capacity(source_width * source_height);
        for y in 0..source_height {
            let position = y * 100 / source_height;
            let stops = if uninstall {
                [(0, 16), (25, 16), (65, 25), (100, 117)]
            } else {
                [(0, 51), (25, 0), (47, 48), (78, 217)]
            };
            let (mut a, mut b) = (stops[3], (100, 255));
            for pair in stops.windows(2) {
                if position <= pair[1].0 {
                    (a, b) = (pair[0], pair[1]);
                    break;
                }
            }
            let alpha = (a.1 * (b.0 - position) + b.1 * (position - a.0)) / (b.0 - a.0);
            let gray = if uninstall || position < 25 { 0 } else { 23 };
            let shade = |value: u8| ((value as usize * (255 - alpha) + gray * alpha) / 255) as u8;
            let first = ((top + y) * width as usize + left) * channels;
            for pixel in rgb[first..first + source_width * channels].chunks_exact(channels) {
                pixels.push([shade(pixel[2]), shade(pixel[1]), shade(pixel[0]), 0]);
            }
        }
        Ok(Self {
            width: source_width as i32,
            height: source_height as i32,
            pixels,
        })
    }

    unsafe fn draw(&self, dc: HDC, width: i32, height: i32) {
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
                0,
                0,
                self.width,
                self.height,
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
    language_expanded: Cell<bool>,
    page: Cell<Page>,
    controls: RefCell<Vec<HWND>>,
    path: Cell<HWND>,
    space: Cell<HWND>,
    primary: Cell<HWND>,
    dpi: i32,
    font: HFONT,
    language_fonts: [HFONT; 3],
    title_font: HFONT,
    button_font: HFONT,
    small_font: HFONT,
    brand_font: HFONT,
    field: HBRUSH,
    panel: HBRUSH,
    art: Artwork,
    translations: HashMap<String, [String; 5]>,
    started: Cell<u64>,
    remove_games: Cell<bool>,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.parent);
            DeleteObject(self.font);
            for font in self.language_fonts {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
            DeleteObject(self.title_font);
            DeleteObject(self.button_font);
            DeleteObject(self.small_font);
            DeleteObject(self.brand_font);
            DeleteObject(self.field);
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
    fn language_font(&self, index: usize) -> Option<HFONT> {
        index
            .checked_sub(2)
            .and_then(|slot| self.language_fonts.get(slot))
            .copied()
            .filter(|font| !font.is_null())
    }

    fn localized_font(&self, fallback: HFONT) -> HFONT {
        self.language_font(self.language.get()).unwrap_or(fallback)
    }

    fn language_label(&self, index: usize) -> &'static str {
        if (2..=4).contains(&index) && self.language_font(index).is_none() {
            return ["Chinese (Simplified)", "Korean", "Japanese"][index - 2];
        }
        LANGUAGE_LABELS[index]
    }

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
            unsafe {
                let font = self.localized_font(self.font);
                SendMessageW(handle, WM_SETFONT, font as usize, 1);
            }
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
        if !handle.is_null() && text(handle) != value {
            unsafe {
                SetWindowTextW(handle, wide(value).as_ptr());
                let parent = GetParent(handle);
                let mut rect = RECT::default();
                GetWindowRect(handle, &mut rect);
                MapWindowPoints(null_mut(), parent, (&mut rect as *mut RECT).cast(), 2);
                RedrawWindow(parent, &rect, null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
            }
        }
    }

    fn agreement(&self, hwnd: HWND) {
        let expression =
            self.tr("I have read and agree to the {terms} and acknowledge the {privacy}.");
        self.checkbox(
            hwnd,
            AGREEMENT,
            "I agree to the Terms of Service and acknowledge the Privacy Policy.",
            [36, 396, 18, 23],
        );
        let mut x = 59;
        let mut remainder = expression;
        unsafe {
            let dc = GetDC(hwnd);
            let small = self.localized_font(self.small_font);
            let previous = SelectObject(dc, small);
            let measure = |value: &str| {
                let wide = wide(value);
                let mut size = windows_sys::Win32::Foundation::SIZE::default();
                GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as i32 - 1, &mut size);
                (size.cx * 96 + self.dpi - 1) / self.dpi
            };
            for (marker, id, label) in [
                ("{terms}", TERMS, self.tr("Terms of Service")),
                ("{privacy}", PRIVACY, self.tr("Privacy Policy")),
            ] {
                if let Some((before, after)) = remainder.split_once(marker) {
                    let width = measure(before);
                    if width > 0 {
                        let part = self.label(hwnd, before, [x, 400, width + 1, 19]);
                        SendMessageW(
                            part,
                            WM_SETFONT,
                            self.localized_font(self.small_font) as usize,
                            1,
                        );
                    }
                    x += width;
                    let width = measure(label) + 3;
                    self.button(hwnd, id, label, [x, 397, width, 20]);
                    x += width;
                    remainder = after;
                }
            }
            let part = self.label(hwnd, remainder, [x, 400, measure(remainder) + 3, 19]);
            SendMessageW(
                part,
                WM_SETFONT,
                self.localized_font(self.small_font) as usize,
                1,
            );
            SelectObject(dc, previous);
            ReleaseDC(hwnd, dc);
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
        let page = self.page.get();
        let fresh = !uninstall && !self.config.existing;
        let is_form = fresh && matches!(page, Page::Language | Page::Confirm);
        let title_y = match page {
            Page::Confirm if fresh => 317,
            Page::Language => 345,
            Page::Confirm if uninstall => 357,
            Page::Working => 436,
            _ => 367,
        };
        let heading = self.put(
            hwnd,
            windows_sys::w!("STATIC"),
            &title,
            if is_form { 0 } else { SS_CENTER },
            0,
            [36, title_y, 702, 30],
        );
        unsafe {
            SendMessageW(
                heading,
                WM_SETFONT,
                self.localized_font(self.title_font) as usize,
                1,
            )
        };
        let brand = self.label(hwnd, "Tia Launcher", [28, 24, 245, 34]);
        unsafe { SendMessageW(brand, WM_SETFONT, self.brand_font as usize, 1) };
        self.button(hwnd, MINIMIZE, "Minimize", [666, 20, 40, 40]);
        let close = self.button(hwnd, CLOSE, self.tr("Close"), [716, 20, 40, 40]);
        unsafe {
            EnableWindow(close, (page != Page::Working) as i32);
        }
        let primary = match page {
            Page::Language => {
                self.button(
                    hwnd,
                    LANGUAGE,
                    self.language_label(self.language.get()),
                    [36, 375, LANGUAGE_WIDTH, 40],
                );
                self.tr("Continue")
            }
            Page::Confirm if uninstall => {
                self.checkbox(
                    hwnd,
                    REMOVE_GAMES,
                    "Also delete game files",
                    [309, 395, 370, 24],
                );
                self.button(hwnd, CANCEL, self.tr("Cancel"), [401, 440, 204, 40]);
                self.tr("Uninstall")
            }
            Page::Confirm if self.config.existing => {
                self.label(
                    hwnd,
                    self.tr("Your existing installation folder will be kept."),
                    [36, 397, 702, 22],
                );
                self.tr("Update now")
            }
            Page::Confirm => {
                let edit = self.put(
                    hwnd,
                    windows_sys::w!("EDIT"),
                    &self.config.directory,
                    WS_TABSTOP | ES_AUTOHSCROLL as u32,
                    DIRECTORY,
                    [45, 354, 642, 21],
                );
                self.path.set(edit);
                unsafe { SendMessageW(edit, EM_SETLIMITTEXT, 239, 0) };
                self.button(hwnd, BROWSE, self.tr("Browse"), [692, 344, 46, 40]);
                let space = self.put(
                    hwnd,
                    windows_sys::w!("STATIC"),
                    "",
                    SS_RIGHT,
                    0,
                    [380, 320, 358, 18],
                );
                unsafe {
                    SendMessageW(
                        space,
                        WM_SETFONT,
                        self.localized_font(self.small_font) as usize,
                        1,
                    )
                };
                self.space.set(space);
                self.agreement(hwnd);
                self.tr("Install")
            }
            Page::Working => {
                unsafe { InvalidateRect(hwnd, null(), 1) };
                return;
            }
            Page::Complete => {
                let note = if self.remove_games.get() {
                    self.tr("Launcher settings and custom files were kept.")
                } else {
                    self.tr("Your game files and launcher settings will be kept.")
                };
                let label = self.put(
                    hwnd,
                    windows_sys::w!("STATIC"),
                    note,
                    SS_CENTER,
                    0,
                    [36, 398, 702, 20],
                );
                unsafe {
                    SendMessageW(
                        label,
                        WM_SETFONT,
                        self.localized_font(self.small_font) as usize,
                        1,
                    );
                }
                self.tr(if uninstall { "Close" } else { "Launch" })
            }
            Page::Failed => self.tr("Close"),
        };
        let place = if uninstall && self.page.get() == Page::Confirm {
            [169, 440, 204, 40]
        } else {
            [285, 436, 204, 40]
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

    fn select_language(&self, hwnd: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let style = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_BACKGROUND | MIM_STYLE,
                dwStyle: MNS_NOCHECK,
                hbrBack: self.panel,
                ..Default::default()
            };
            SetMenuInfo(menu, &style);
            for index in 0..LANGUAGE_LABELS.len() {
                let mut label = wide(self.language_label(index));
                let item = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING,
                    fType: MFT_OWNERDRAW,
                    fState: if index == self.language.get() {
                        MFS_CHECKED
                    } else {
                        MFS_UNCHECKED
                    },
                    wID: (index + 1) as u32,
                    dwTypeData: label.as_mut_ptr(),
                    ..Default::default()
                };
                if InsertMenuItemW(menu, index as u32, 1, &item) == 0 {
                    DestroyMenu(menu);
                    return;
                }
            }
            let control = GetDlgItem(hwnd, LANGUAGE as i32);
            let mut rect = RECT::default();
            GetWindowRect(control, &mut rect);
            let anchor = TPMPARAMS {
                cbSize: size_of::<TPMPARAMS>() as u32,
                rcExclude: rect,
            };
            self.language_expanded.set(true);
            InvalidateRect(control, null(), 0);
            UpdateWindow(control);
            let selected = TrackPopupMenuEx(
                menu,
                TPM_LEFTALIGN | TPM_RETURNCMD | TPM_NONOTIFY | TPM_VERTICAL,
                rect.left,
                rect.bottom + self.px(4),
                hwnd,
                &anchor,
            );
            self.language_expanded.set(false);
            InvalidateRect(control, null(), 0);
            DestroyMenu(menu);
            if let Some(index) = language_index(selected as u32)
                && self.language.replace(index) != index
            {
                self.render(hwnd);
                RedrawWindow(
                    hwnd,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                );
            }
        }
    }

    fn activate(&self, hwnd: HWND, id: u16) -> Result<()> {
        match (self.page.get(), id) {
            (_, MINIMIZE) => unsafe {
                ShowWindow(hwnd, SW_MINIMIZE);
            },
            (_, CLOSE) => unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            },
            (Page::Language, LANGUAGE) => self.select_language(hwnd),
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
                self.remove_games
                    .set(self.config.uninstall && self.checked(hwnd, REMOVE_GAMES));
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
                left: self.px(34),
                top: self.px(472),
                right: self.px(740),
                bottom: self.px(480),
            };
            unsafe { InvalidateRect(hwnd, &bar, 0) };
        }
    }
}

unsafe fn rounded(dc: HDC, rect: RECT, radius: i32, color: u32) {
    unsafe {
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        let pen = SelectObject(dc, GetStockObject(NULL_PEN));
        SetDCBrushColor(dc, color);
        RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right + 1,
            rect.bottom + 1,
            radius,
            radius,
        );
        SelectObject(dc, brush);
        SelectObject(dc, pen);
    }
}

fn language_index(item_id: u32) -> Option<usize> {
    item_id
        .checked_sub(1)
        .map(|value| value as usize)
        .filter(|&index| index < LANGUAGE_LABELS.len())
}

unsafe fn paint_language(window: &Window, item: &DRAWITEMSTRUCT) {
    let Some(index) = language_index(item.itemID) else {
        return;
    };
    unsafe {
        let dc = item.hDC;
        let rect = item.rcItem;
        SetDCBrushColor(dc, PANEL);
        FillRect(dc, &rect, GetStockObject(DC_BRUSH));
        let active = index == window.language.get();
        let highlighted = item.itemState & ODS_SELECTED != 0;
        if active || highlighted {
            let mut row = rect;
            InflateRect(&mut row, -window.px(6), -window.px(2));
            rounded(
                dc,
                row,
                window.px(10),
                if highlighted { 0x494647 } else { FIELD },
            );
        }
        let saved = SelectObject(dc, window.language_font(index).unwrap_or(window.font));
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, LIGHT);
        let mut label = RECT {
            left: rect.left + window.px(20),
            ..rect
        };
        DrawTextW(
            dc,
            wide(window.language_label(index)).as_ptr(),
            -1,
            &mut label,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
        );
        if active {
            let pen = CreatePen(PS_SOLID, window.px(2).max(1), ACCENT);
            if !pen.is_null() {
                let previous = SelectObject(dc, pen);
                let x = rect.right - window.px(23);
                let y = (rect.top + rect.bottom) / 2;
                MoveToEx(dc, x - window.px(5), y, null_mut());
                LineTo(dc, x - window.px(1), y + window.px(3));
                LineTo(dc, x + window.px(5), y - window.px(4));
                SelectObject(dc, previous);
                DeleteObject(pen);
            }
        }
        SelectObject(dc, saved);
    }
}

unsafe fn paint_control(window: &Window, item: &DRAWITEMSTRUCT) {
    unsafe {
        let rect = item.rcItem;
        let id = item.CtlID as u16;
        let selected = item.itemState & ODS_SELECTED != 0;
        let disabled = item.itemState & ODS_DISABLED != 0;
        SetBkMode(item.hDC, TRANSPARENT as i32);
        let chrome = matches!(id, MINIMIZE | CLOSE);
        let link = matches!(id, TERMS | PRIVACY);
        let language = id == LANGUAGE;
        let accent = id == PRIMARY
            && (!window.config.uninstall || window.page.get() != Page::Confirm)
            || id == CANCEL;
        let fill = if chrome {
            if selected { 0x40403c } else { 0x191717 }
        } else if language {
            if selected { 0x504740 } else { FIELD }
        } else if accent {
            if disabled {
                0x3c636b
            } else if selected {
                0x9af1ff
            } else {
                ACCENT
            }
        } else if selected {
            0xfcf9f9
        } else {
            0xe1dede
        };
        let foreground = if link {
            ACCENT
        } else if chrome || id == BROWSE || language {
            LIGHT
        } else {
            DARK
        };
        if !link && id != BROWSE {
            rounded(
                item.hDC,
                rect,
                window.px(if language { 18 } else { 40 }),
                fill,
            );
        }
        SetTextColor(item.hDC, foreground);
        let check = id == PRIMARY
            && matches!(window.page.get(), Page::Language | Page::Confirm)
            && (!window.config.existing || window.config.uninstall);
        let has_icon = check || id == CANCEL;
        let x = if has_icon || language {
            rect.right - window.px(21)
        } else {
            (rect.left + rect.right) / 2
        };
        let y = (rect.top + rect.bottom) / 2;
        if has_icon {
            let r = window.px(10);
            rounded(
                item.hDC,
                RECT {
                    left: x - r,
                    top: y - r,
                    right: x + r,
                    bottom: y + r,
                },
                2 * r,
                DARK,
            );
        }
        if has_icon || chrome || id == BROWSE || language {
            let pen = CreatePen(
                PS_SOLID,
                window.px(2).max(1),
                if has_icon { fill } else { foreground },
            );
            if !pen.is_null() {
                let previous = SelectObject(item.hDC, pen);
                let d = window.px(4);
                let e = window.px(7);
                let draw = |points: &[(i32, i32)]| {
                    let (left, top) = points[0];
                    MoveToEx(item.hDC, x + left, y + top, null_mut());
                    for &(left, top) in &points[1..] {
                        LineTo(item.hDC, x + left, y + top);
                    }
                };
                if check {
                    draw(&[(-d, 0), (-1, d), (d + 2, -d)]);
                } else if id == MINIMIZE {
                    draw(&[(-e, 0), (e, 0)]);
                } else if language {
                    let tip = if window.language_expanded.get() {
                        -2
                    } else {
                        2
                    };
                    draw(&[(-d, -tip), (0, tip), (d, -tip)]);
                } else if id == BROWSE {
                    draw(&[
                        (-e, -d),
                        (-1, -d),
                        (2, -1),
                        (e, -1),
                        (e, d + 2),
                        (-e, d + 2),
                        (-e, -d),
                    ]);
                } else {
                    draw(&[(-d, -d), (d, d)]);
                    draw(&[(d, -d), (-d, d)]);
                }
                SelectObject(item.hDC, previous);
                DeleteObject(pen);
            }
        }
        if !chrome && id != BROWSE {
            let (font, alignment) = if link {
                (window.localized_font(window.small_font), DT_LEFT)
            } else if language {
                (window.localized_font(window.font), DT_LEFT)
            } else {
                (window.localized_font(window.button_font), DT_CENTER)
            };
            let previous = SelectObject(item.hDC, font);
            let mut label = rect;
            if language {
                label.left += window.px(21);
            }
            DrawTextW(
                item.hDC,
                wide(&text(item.hwndItem)).as_ptr(),
                -1,
                &mut label,
                alignment | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            SelectObject(item.hDC, previous);
        }
        if item.itemState & ODS_FOCUS != 0 {
            let mut focus = rect;
            InflateRect(&mut focus, -4, -4);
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
                if window.page.get() != Page::Working || paint.rcPaint.top < window.px(466) {
                    window.art.draw(dc, bounds.right, bounds.bottom);
                    if window.config.uninstall {
                        bounds.top = window.px(if window.page.get() == Page::Working {
                            426
                        } else {
                            329
                        });
                        FillRect(dc, &bounds, window.panel);
                    }
                    if !window.config.uninstall
                        && !window.config.existing
                        && window.page.get() == Page::Confirm
                    {
                        rounded(
                            dc,
                            RECT {
                                left: window.px(36),
                                top: window.px(344),
                                right: window.px(738),
                                bottom: window.px(384),
                            },
                            window.px(18),
                            FIELD,
                        );
                    }
                }
                if window.page.get() == Page::Working {
                    let bar = RECT {
                        left: window.px(34),
                        top: window.px(472),
                        right: window.px(740),
                        bottom: window.px(480),
                    };
                    rounded(dc, bar, window.px(8), FIELD);
                    let left = 34 + (window.started.get() % 54 * 9) as i32;
                    rounded(
                        dc,
                        RECT {
                            left: window.px(left),
                            right: window.px(left + 220),
                            ..bar
                        },
                        window.px(8),
                        ACCENT,
                    );
                }
                let size = window.px(40);
                let frame =
                    CreateRoundRectRgn(0, 0, bounds.right + 1, bounds.bottom + 1, size, size);
                let outline = CreateSolidBrush(0x494745);
                let thickness = window.px(1).max(1);
                FrameRgn(dc, frame, outline, thickness, thickness);
                DeleteObject(outline);
                DeleteObject(frame);
                EndPaint(hwnd, &paint);
            }
            WM_NCHITTEST => {
                let mut point = POINT {
                    x: lparam as i16 as i32,
                    y: (lparam >> 16) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut point);
                if point.x < window.px(658) && point.y < window.px(94) {
                    return HTCAPTION as isize;
                }
                return HTCLIENT as isize;
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                SetTextColor(wparam as HDC, LIGHT);
                SetBkMode(wparam as HDC, TRANSPARENT as i32);
                return GetStockObject(HOLLOW_BRUSH) as isize;
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                SetTextColor(wparam as HDC, LIGHT);
                SetBkColor(wparam as HDC, FIELD);
                return window.field as isize;
            }
            WM_MEASUREITEM => {
                let item = &mut *(lparam as *mut MEASUREITEMSTRUCT);
                if item.CtlType != ODT_MENU || language_index(item.itemID).is_none() {
                    return DefWindowProcW(hwnd, message, wparam, lparam);
                }
                item.itemWidth = window.px(LANGUAGE_WIDTH - 18) as u32;
                item.itemHeight = window.px(LANGUAGE_ITEM_HEIGHT) as u32;
                return 1;
            }
            WM_DRAWITEM => {
                let item = &*(lparam as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    paint_language(window, item);
                } else {
                    paint_control(window, item);
                }
                return 1;
            }
            WM_COMMAND => {
                let id = wparam as u16;
                let event = (wparam >> 16) as u16 as u32;
                if id == DIRECTORY || id == AGREEMENT {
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

fn language_fonts(dpi: i32) -> [HFONT; 3] {
    let families = [
        [
            "Microsoft YaHei UI",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
            "SimSun",
        ],
        ["Malgun Gothic", "맑은 고딕", "Noto Sans CJK KR", "Gulim"],
        [
            "Yu Gothic UI",
            "Meiryo UI",
            "Noto Sans CJK JP",
            "MS UI Gothic",
        ],
    ];
    unsafe {
        let dc = GetDC(null_mut());
        if dc.is_null() {
            return [null_mut(); 3];
        }
        let result = std::array::from_fn(|index| {
            let label: Vec<_> = LANGUAGE_LABELS[index + 2].encode_utf16().collect();
            let mut glyphs = vec![0; label.len()];
            for name in families[index] {
                let mut font = LOGFONTW {
                    lfHeight: -14 * dpi / 96,
                    lfWeight: 400,
                    lfCharSet: DEFAULT_CHARSET,
                    lfQuality: CLEARTYPE_QUALITY,
                    ..Default::default()
                };
                let face = wide(name);
                font.lfFaceName[..face.len()].copy_from_slice(&face);
                let handle = CreateFontIndirectW(&font);
                if handle.is_null() {
                    continue;
                }
                let previous = SelectObject(dc, handle);
                let count = GetGlyphIndicesW(
                    dc,
                    label.as_ptr(),
                    label.len() as i32,
                    glyphs.as_mut_ptr(),
                    GGI_MARK_NONEXISTING_GLYPHS,
                );
                SelectObject(dc, previous);
                if count == label.len() as u32 && !glyphs.contains(&u16::MAX) {
                    return handle;
                }
                DeleteObject(handle);
            }
            null_mut()
        });
        ReleaseDC(null_mut(), dc);
        result
    }
}

pub fn run(directory: &Path, config: SetupConfig) -> Result<()> {
    let art = Artwork::decode(
        if config.uninstall {
            UNINSTALL_ART
        } else {
            INSTALL_ART
        },
        config.uninstall,
    )?;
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
            language_expanded: Cell::new(false),
            directory: directory.to_owned(),
            page: Cell::new(page),
            controls: RefCell::new(Vec::new()),
            path: Cell::new(null_mut()),
            space: Cell::new(null_mut()),
            primary: Cell::new(null_mut()),
            dpi,
            font: font(14, 400),
            language_fonts: language_fonts(dpi),
            title_font: font(16, 550),
            button_font: font(14, 650),
            small_font: font(12, 400),
            brand_font: font(25, 750),
            field: CreateSolidBrush(FIELD),
            panel: CreateSolidBrush(PANEL),
            started: Cell::new(0),
            remove_games: Cell::new(false),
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
        let style = WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX;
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
        let round = window.px(40);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, round, round);
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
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
