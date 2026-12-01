//! AppKit glue: app icons, SF Symbols, running apps, quitting apps, the
//! native quit dialog, and reveal in Finder.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use base64::Engine;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSApplicationActivationPolicy, NSBitmapImageFileType, NSBitmapImageRep, NSImage,
    NSImageSymbolConfiguration, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

fn png_data_url(image: &NSImage, px: f64) -> Option<String> {
    let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(px, px));
    // SAFETY: rect is a valid pointer; no context or hints.
    let cg = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
    // SAFETY: empty properties dictionary of the right type.
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    let bytes = data.to_vec();
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

static ICONS: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

/// The Finder icon for an app bundle or executable, 32 pt at 2x.
pub fn app_icon(path: &str) -> Option<String> {
    let key = bundle_path(path).unwrap_or_else(|| path.to_string());
    if let Some(hit) = ICONS.lock().ok()?.get_or_insert_with(HashMap::new).get(&key) {
        return hit.clone();
    }
    let ws = NSWorkspace::sharedWorkspace();
    let img = ws.iconForFile(&NSString::from_str(&key));
    let url = png_data_url(&img, 64.0);
    ICONS.lock().ok()?.get_or_insert_with(HashMap::new).insert(key, url.clone());
    url
}

/// `/Applications/Safari.app/Contents/MacOS/Safari` -> `/Applications/Safari.app`.
pub fn bundle_path(path: &str) -> Option<String> {
    let idx = path.find(".app/Contents/")?;
    Some(path[..idx + 4].to_string())
}

/// An SF Symbol rendered black-on-transparent for use as a CSS mask.
pub fn symbol(name: &str, point_size: f64, weight: f64) -> Option<String> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(point_size, weight);
    let image = image.imageWithSymbolConfiguration(&config)?;
    let size = image.size();
    let scale = 2.0;
    let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size.width * scale, size.height * scale));
    // SAFETY: as above.
    let cg = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
    let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(format!(
        "{}|{}|{}",
        size.width,
        size.height,
        base64::engine::general_purpose::STANDARD.encode(data.to_vec())
    ))
}

/// Pids of apps that show in the Dock (regular activation policy).
pub fn windowed_pids() -> HashSet<i32> {
    let ws = NSWorkspace::sharedWorkspace();
    ws.runningApplications()
        .iter()
        .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .map(|a| a.processIdentifier())
        .collect()
}

pub fn running_app(pid: i32) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
}

/// Asks an app to quit the polite way (it may show save dialogs). Returns
/// false if `pid` is not an app or AppKit refused.
pub fn terminate_app(pid: i32, force: bool) -> bool {
    match running_app(pid) {
        Some(app) => {
            if force {
                app.forceTerminate()
            } else {
                app.terminate()
            }
        }
        None => false,
    }
}

pub fn app_bundle_for_pid(pid: i32) -> Option<String> {
    running_app(pid)
        .and_then(|a| a.bundleURL())
        .and_then(|u| u.path())
        .map(|p| p.to_string())
}

/// What the person chose in the quit dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuitChoice {
    Quit,
    ForceQuit,
    Cancel,
}

/// Activity Monitor's dialog: "Are you sure you want to quit this process?"
/// with Quit (default), Cancel and Force Quit. Must run on the main thread.
pub fn confirm_quit(mtm: MainThreadMarker, name: &str) -> QuitChoice {
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str("Are you sure you want to quit this process?"));
    alert.setInformativeText(&NSString::from_str(&format!("Do you really want to quit “{name}”?")));
    alert.addButtonWithTitle(&NSString::from_str("Quit"));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    alert.addButtonWithTitle(&NSString::from_str("Force Quit"));
    match alert.runModal() {
        1000 => QuitChoice::Quit,
        1002 => QuitChoice::ForceQuit,
        _ => QuitChoice::Cancel,
    }
}

/// A simple informational alert (errors from actions).
pub fn inform(mtm: MainThreadMarker, title: &str, body: &str) {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(body));
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    alert.runModal();
}

pub fn reveal_in_finder(path: &str) {
    let target = bundle_path(path).unwrap_or_else(|| path.to_string());
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(target).status();
}

/// True when running from a signed .app bundle (needed for UserNotifications).
pub fn in_app_bundle() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.contains(".app/Contents/MacOS/")))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    #[test]
    fn bundle_paths() {
        assert_eq!(super::bundle_path("/Applications/Safari.app/Contents/MacOS/Safari").as_deref(), Some("/Applications/Safari.app"));
        assert_eq!(
            super::bundle_path("/Applications/Google Chrome.app/Contents/Frameworks/x.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper").as_deref(),
            Some("/Applications/Google Chrome.app")
        );
        assert_eq!(super::bundle_path("/usr/sbin/cfprefsd"), None);
    }

    #[test]
    fn renders_symbol_and_icon() {
        let s = super::symbol("xmark.octagon", 15.0, 0.0).expect("symbol renders");
        assert!(s.split('|').count() == 3);
        let icon = super::app_icon("/System/Applications/Calculator.app/Contents/MacOS/Calculator").expect("icon");
        assert!(icon.starts_with("data:image/png;base64,"));
    }
}
