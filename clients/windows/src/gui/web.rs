//! One WebView2 inside one of our windows, showing a page from the binary.
//!
//! The page comes only from memory (`app::ui`, served for
//! https://app.freefall.invalid/ with a strict Content-Security-Policy).
//! Navigation anywhere else, new windows, downloads and permission requests
//! (camera, microphone, location, ...) are refused. Dev tools, the context
//! menu and the browser's own shortcuts are off in release builds; autofill
//! and password saving are always off (the setup screen has a key field).
//! Bridge messages count only from our own origin.

use std::path::Path;
use std::sync::mpsc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_COLOR, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2_4,
    ICoreWebView2Controller, ICoreWebView2Controller2, ICoreWebView2Environment, ICoreWebView2EnvironmentOptions,
    ICoreWebView2Settings4,
};
use webview2_com::{
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DownloadStartingEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

use crate::app::ui;

fn err(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn wv_err(what: &str) -> impl Fn(webview2_com::Error) -> String + '_ {
    move |e| format!("{what}: {e:?}")
}

/// The WebView2 environment, one for the app: its data (cache, local
/// storage) in `%LOCALAPPDATA%\Freefall\WebView2`.
pub fn environment(user_data: &Path) -> Result<ICoreWebView2Environment, String> {
    let (tx, rx) = mpsc::channel();
    let folder = HSTRING::from(user_data.as_os_str());
    let options: ICoreWebView2EnvironmentOptions = CoreWebView2EnvironmentOptions::default().into();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            // SAFETY: the strings and the handler live until the call returns.
            unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &handler) }
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |code, environment| {
            code?;
            let _ = tx.send(environment.ok_or_else(|| windows::core::Error::from(E_POINTER)));
            Ok(())
        }),
    )
    .map_err(wv_err("WebView2 (is the WebView2 Runtime installed?)"))?;
    rx.recv()
        .map_err(|_| "WebView2 did not start".to_string())?
        .map_err(err("WebView2"))
}

pub struct WebView {
    pub controller: ICoreWebView2Controller,
    pub view: ICoreWebView2,
}

/// The page's own URL for a file of ours.
pub fn url(file: &str) -> String {
    format!("{}/{file}", ui::ORIGIN)
}

impl WebView {
    /// A WebView filling `hwnd`, showing `page` (a file of `app::ui`).
    /// `on_message` gets each bridge message's JSON, from our origin only.
    /// `transparent`: no background of its own (the floating drop).
    pub fn new(
        env: &ICoreWebView2Environment,
        hwnd: HWND,
        page: &str,
        transparent: bool,
        mut on_message: impl FnMut(String) + 'static,
    ) -> Result<WebView, String> {
        let (tx, rx) = mpsc::channel();
        let env2 = env.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                // SAFETY: our own window; the handler lives until called.
                unsafe { env2.CreateCoreWebView2Controller(hwnd, &handler) }.map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |code, controller| {
                code?;
                let _ = tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                Ok(())
            }),
        )
        .map_err(wv_err("WebView2 controller"))?;
        let controller = rx
            .recv()
            .map_err(|_| "WebView2 did not start".to_string())?
            .map_err(err("WebView2 controller"))?;

        // SAFETY: COM calls on the objects just created, on this (UI) thread.
        unsafe {
            if transparent && let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 0, R: 0, G: 0, B: 0 });
            }
            let view = controller.CoreWebView2().map_err(err("WebView2"))?;
            let settings = view.Settings().map_err(err("WebView2 settings"))?;
            let debug = cfg!(debug_assertions);
            let _ = settings.SetAreDevToolsEnabled(debug);
            let _ = settings.SetAreDefaultContextMenusEnabled(debug);
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetIsZoomControlEnabled(false);
            let _ = settings.SetAreHostObjectsAllowed(false);
            let _ = settings.SetAreDefaultScriptDialogsEnabled(false);
            let _ = settings.SetIsBuiltInErrorPageEnabled(false);
            if let Ok(s3) = settings.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3>() {
                let _ = s3.SetAreBrowserAcceleratorKeysEnabled(debug);
            }
            if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
                let _ = s4.SetIsGeneralAutofillEnabled(false);
                let _ = s4.SetIsPasswordAutosaveEnabled(false);
            }

            // The page, from memory.
            let filter = HSTRING::from(format!("{}/*", ui::ORIGIN));
            view.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
                .map_err(err("WebView2 filter"))?;
            let env3 = env.clone();
            let mut token = 0i64;
            view.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut uri = PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let (status, reason, body, kind) = match ui::path_of(&uri).and_then(ui::file) {
                        Some((body, kind)) => (200, "OK", body, kind),
                        None => (404, "Not Found", &b""[..], "text/plain"),
                    };
                    let stream = SHCreateMemStream(Some(body));
                    let headers = HSTRING::from(format!(
                        "Content-Type: {kind}\r\nContent-Security-Policy: {}\r\nCache-Control: no-store\r\n\
                         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer",
                        ui::CSP
                    ));
                    let response =
                        env3.CreateWebResourceResponse(stream.as_ref(), status, &HSTRING::from(reason), &headers)?;
                    args.SetResponse(&response)?;
                    Ok(())
                })),
                &mut token,
            )
            .map_err(err("WebView2 resources"))?;

            // Nowhere but our own pages.
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(|_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    if ui::path_of(&take_pwstr(uri)).is_none() {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )
            .map_err(err("WebView2 navigation"))?;
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?; // no new window, no navigation
                    }
                    Ok(())
                })),
                &mut token,
            )
            .map_err(err("WebView2 windows"))?;
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    Ok(())
                })),
                &mut token,
            )
            .map_err(err("WebView2 permissions"))?;
            if let Ok(v4) = view.cast::<ICoreWebView2_4>() {
                v4.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(|_, args| {
                        if let Some(args) = args {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(err("WebView2 downloads"))?;
            }

            // The bridge.
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut source = PWSTR::null();
                    args.Source(&mut source)?;
                    if ui::path_of(&take_pwstr(source)).is_none() {
                        return Ok(()); // not our page
                    }
                    let mut json = PWSTR::null();
                    if args.WebMessageAsJson(&mut json).is_ok() {
                        on_message(take_pwstr(json));
                    }
                    Ok(())
                })),
                &mut token,
            )
            .map_err(err("WebView2 messages"))?;

            let web = WebView { controller, view };
            web.fit(hwnd);
            web.controller.SetIsVisible(true).map_err(err("WebView2"))?;
            web.view
                .Navigate(&HSTRING::from(url(page)))
                .map_err(err("WebView2 navigate"))?;
            Ok(web)
        }
    }

    /// Fill the window's client area.
    pub fn fit(&self, hwnd: HWND) {
        let mut rect = RECT::default();
        // SAFETY: our own window and controller.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect);
            let _ = self.controller.SetBounds(rect);
        }
    }

    /// Send one bridge message (JSON) to the page.
    pub fn post(&self, json: &str) {
        // SAFETY: called on the UI thread that created the view.
        let _ = unsafe { self.view.PostWebMessageAsJson(&HSTRING::from(json)) };
    }

    pub fn focus(&self) {
        // SAFETY: as above.
        let _ = unsafe { self.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }

    /// The window moved: WebView2 places its popups (selects) from this.
    pub fn moved(&self) {
        // SAFETY: as above.
        let _ = unsafe { self.controller.NotifyParentWindowPositionChanged() };
    }

    pub fn close(&self) {
        // SAFETY: as above; the controller is not used after this.
        let _ = unsafe { self.controller.Close() };
    }
}
