//! A real window instead of a browser tab.
//!
//! Why not Tauri: Tauri is this plus a build script, a frontend build step, a
//! capabilities file, an IPC allow-list and a bundler — for a page that is one
//! HTML file and a server that already exists. `wry` is the WebView Tauri uses
//! underneath; taking it directly is this module, and no new toolchain.
//!
//! Why not a native toolkit (egui / iced / gpui): the editor is 1,500 lines of
//! canvas and text-editing JavaScript that already works. Rewriting it in a
//! retained-mode UI is a month, and every widget would start from zero.
//!
//! What the window buys, concretely: a Dock icon and a real app name in the
//! switcher, ⌘W and ⌘Q behaving, no address bar, no tab that can be closed by
//! accident, and a free port (0) so a second editor is not a bind error.

use std::sync::Arc;

use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

/// What the page reports about itself when `KIWI_PROBE=1`.
///
/// A blank window has five possible causes — no HTML, no script, no server, a
/// screenshot that cannot see a GPU layer, or a view that never became visible —
/// and they have different fixes. This distinguishes them from the inside: node
/// count says the document parsed, the fetch says the WebView reached this
/// process, the `hidden`/`display` dumps say which view is actually on screen,
/// and the pixel count reads the canvas back so "it drew" is a number and not a
/// hope. Off by default; it is a diagnostic, not a feature.
const PROBE: &str = r#"window.addEventListener('load', function () {
  var n = document.querySelectorAll('*').length;
  post('loaded ' + document.title + ' nodes=' + n);
  var tabs = document.querySelectorAll('#tabs .tab');
  var on = document.querySelector('#tabs .tab.on');
  post('tabs=' + tabs.length + ' active=' + (on ? on.textContent : 'none') +
       ' view=' + location.hash);
  fetch('/api/tree').then(function (r) { return r.json(); })
    .then(function (j) { post('talked to the server: ' + JSON.stringify(j).slice(0, 70)); })
    .catch(function (e) { post('server unreachable: ' + e); });
  setTimeout(function () {
    function s(id) {
      var e = document.getElementById(id);
      if (!e) return id + '=missing';
      return id + '(hidden=' + e.hidden + ',display=' +
        getComputedStyle(e).display + ',w=' + e.clientWidth + ')';
    }
    post('after 2s: ' + s('view-code') + ' ' + s('view-warp') + ' ' +
         s('view-star') + ' ' + s('view-preview'));
    var rail = document.querySelector('#rail button.on');
    post('rail on=' + (rail ? rail.getAttribute('data-view') : 'none'));
    ['warp', 'star'].forEach(function (id) {
      var c = document.getElementById(id);
      if (!c || !c.width) { post('canvas ' + id + ': none'); return; }
      var d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
      var ink = 0;
      for (var i = 3; i < d.length; i += 4) if (d[i] > 8) ink++;
      post('canvas ' + id + ' ' + c.width + 'x' + c.height + ' painted=' + ink);
    });
  }, 2000);
});
function post(m) { try { window.ipc.postMessage(m); } catch (e) {} }"#;

/// Open the editor in a window and block until it is closed.
pub fn open(root: &std::path::Path) -> ! {
    // Port 0: the OS picks. A stale process on 4270, or a second editor, is
    // then not "address already in use" — it is someone else's port.
    let (listener, addr) = crate::server::bind("127.0.0.1:0");
    // `KIWI_START_VIEW=star` opens the timeline instead of the code, which is
    // the difference between "check the window appears" and "check the canvas
    // draws", and a screenshot can only answer the second one.
    let view = std::env::var("KIWI_START_VIEW").unwrap_or_default();
    let url = if view.is_empty() {
        format!("http://{addr}/")
    } else {
        format!("http://{addr}/#{view}")
    };
    println!("+ editor window at {url}");

    let root = Arc::new(root.to_path_buf());
    std::thread::spawn(move || crate::server::accept(listener, root));

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Kiwi")
        .with_inner_size(LogicalSize::new(1320.0, 840.0))
        .with_min_inner_size(LogicalSize::new(880.0, 560.0))
        // Off by default — an editor that follows you into every Space is a
        // nuisance. On when KIWI_ALL_SPACES=1, which is what a screen recording
        // or a side-by-side demo needs.
        .with_visible_on_all_workspaces(std::env::var_os("KIWI_ALL_SPACES").is_some())
        .build(&event_loop)
        .unwrap_or_else(|e| crate::fail(&format!("cannot open a window: {e}")));

    let probe = std::env::var_os("KIWI_PROBE").is_some();
    let builder = WebViewBuilder::new()
        .with_url(&url)
        .with_initialization_script(if probe { PROBE } else { "" });
    // Dropping the WebView closes the page, so it has to outlive `run`.
    let webview = builder
        .with_ipc_handler(move |req| {
            if probe {
                println!("  . {}", req.body());
            }
        })
        .build(&window)
        .unwrap_or_else(|e| crate::fail(&format!("cannot create the web view: {e}")));

    // A binary run from a terminal has no bundle, so macOS does not treat it as
    // an app that may come forward: the window is created behind whatever is
    // already on screen and looks like it never opened. Asking for focus is what
    // makes `kiwi editor --window` behave like something you launched.
    window.set_focus();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
        // Touched only to keep it alive; the name says why it is here.
        let _ = &webview;
    });
}
