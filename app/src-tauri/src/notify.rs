//! macOS notifications with one-tap fixes ("Quit", "Force Quit", "Restart")
//! right on the banner, through UserNotifications.
//!
//! UserNotifications only works from a real .app bundle. When Vigil runs
//! unbundled (cargo run / tauri dev) alerts fall back to a plain banner.

use std::sync::{Arc, OnceLock};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions, UNNotificationRequest,
    UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use tauri::{AppHandle, Emitter, Manager};
use vigil_history::store::AlertRecord;

use crate::collector::Shared;

static APP: OnceLock<AppHandle> = OnceLock::new();
static DELEGATE: OnceLock<SendDelegate> = OnceLock::new();

struct SendDelegate(#[allow(dead_code)] Retained<Delegate>);
// SAFETY: the delegate is only kept alive here; AppKit calls it on the main thread.
unsafe impl Send for SendDelegate {}
unsafe impl Sync for SendDelegate {}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "VigilNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            // Show banners even while Vigil is the frontmost app.
            completion.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &block2::DynBlock<dyn Fn()>,
        ) {
            let action = response.actionIdentifier().to_string();
            let ident = response.notification().request().identifier().to_string();
            handle_response(&ident, &action);
            completion.call(());
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

/// Identifier format: `alert|<id>|<pid>|<path>`.
fn encode(a: &AlertRecord) -> String {
    format!("alert|{}|{}|{}", a.id, a.pid.unwrap_or(0), a.path.clone().unwrap_or_default())
}

fn decode(ident: &str) -> Option<(i64, i32, Option<String>)> {
    let mut it = ident.splitn(4, '|');
    if it.next()? != "alert" {
        return None;
    }
    let id = it.next()?.parse().ok()?;
    let pid = it.next()?.parse().ok()?;
    let path = it.next().filter(|p| !p.is_empty()).map(str::to_string);
    Some((id, pid, path))
}

fn handle_response(ident: &str, action: &str) {
    let Some(app) = APP.get().cloned() else { return };
    let Some((id, pid, path)) = decode(ident) else { return };
    let default = unsafe { UNNotificationDefaultActionIdentifier }.to_string();
    if action == default {
        crate::tray::show_main(&app);
        let _ = app.emit_to("main", "menu", crate::menu::MenuAction { action: "alerts".into(), value: None });
        return;
    }
    let fix = action.to_string();
    let shared = app.state::<Arc<Shared>>().inner().clone();
    std::thread::spawn(move || {
        let r = match fix.as_str() {
            "quit" => crate::commands::quit(&shared, pid, false),
            "forceQuit" => crate::commands::quit(&shared, pid, true),
            "restart" => crate::commands::restart(&shared, pid, path.as_deref()),
            _ => return,
        };
        match r {
            Ok(()) => {
                if let Ok(store) = shared.store.lock() {
                    let _ = store.resolve_alert(id, vigil_core::time::now_unix(), &fix);
                }
                let _ = app.emit("alert-resolved", (id, fix));
            }
            Err(msg) => fallback_banner("Vigil couldn’t fix that", &msg),
        }
    });
}

fn action(id: &str, title: &str, destructive: bool) -> Retained<UNNotificationAction> {
    let opts = if destructive { UNNotificationActionOptions::Destructive } else { UNNotificationActionOptions::empty() };
    UNNotificationAction::actionWithIdentifier_title_options(&NSString::from_str(id), &NSString::from_str(title), opts)
}

fn category(id: &str, actions: &[Retained<UNNotificationAction>]) -> Retained<UNNotificationCategory> {
    let refs: Vec<&UNNotificationAction> = actions.iter().map(|a| &**a).collect();
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(id),
        &NSArray::from_slice(&refs),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    )
}

/// The category whose buttons match the alert's fixes.
fn category_for(fixes: &[String]) -> &'static str {
    let has = |f: &str| fixes.iter().any(|x| x == f);
    match (has("quit"), has("restart")) {
        (true, true) => "fix-restart",
        (true, false) => "fix-quit",
        _ => "info",
    }
}

pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    if !crate::mac::in_app_bundle() {
        log::info!("not running from an app bundle; notifications use plain banners");
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let delegate = Delegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let _ = DELEGATE.set(SendDelegate(delegate));

    let quit = action("quit", "Quit", false);
    let force = action("forceQuit", "Force Quit", true);
    let restart = action("restart", "Restart", false);
    let cats = [
        category("fix-restart", &[restart.clone(), quit.clone(), force.clone()]),
        category("fix-quit", &[quit, force]),
        category("info", &[]),
    ];
    let refs: Vec<&UNNotificationCategory> = cats.iter().map(|c| &**c).collect();
    center.setNotificationCategories(&NSSet::from_slice(&refs));

    let done = RcBlock::new(|granted: Bool, _err: *mut NSError| {
        log::info!("notifications allowed: {}", granted.as_bool());
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
}

pub fn post(_app: &AppHandle, a: &AlertRecord) {
    if !crate::mac::in_app_bundle() || DELEGATE.get().is_none() {
        fallback_banner(&a.title, &a.body);
        return;
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&a.title));
    content.setBody(&NSString::from_str(&a.body));
    content.setCategoryIdentifier(&NSString::from_str(category_for(&a.fixes)));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&encode(a)), &content, None);
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let done = RcBlock::new(|err: *mut NSError| {
        if !err.is_null() {
            let e = unsafe { &*err };
            log::warn!("notification failed: {}", e.localizedDescription());
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
}

/// A plain banner through AppleScript, used when UserNotifications isn't available.
fn fallback_banner(title: &str, body: &str) {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!("display notification \"{}\" with title \"Vigil\" subtitle \"{}\"", esc(body), esc(title));
    let _ = std::process::Command::new("/usr/bin/osascript").arg("-e").arg(script).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_roundtrip() {
        let a = AlertRecord { id: 42, pid: Some(651), path: Some("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into()), ..Default::default() };
        let (id, pid, path) = decode(&encode(&a)).unwrap();
        assert_eq!((id, pid), (42, 651));
        assert_eq!(path.as_deref(), a.path.as_deref());
        assert!(decode("other|1|2|").is_none());
        let b = AlertRecord { id: 1, ..Default::default() };
        assert_eq!(decode(&encode(&b)).unwrap().2, None);
    }

    #[test]
    fn categories_match_fixes() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(category_for(&s(&["quit", "forceQuit", "restart"])), "fix-restart");
        assert_eq!(category_for(&s(&["quit", "forceQuit"])), "fix-quit");
        assert_eq!(category_for(&[]), "info");
    }
}
