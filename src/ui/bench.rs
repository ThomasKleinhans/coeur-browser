
//! Release-only loopback workload. No browser switches or page IPC.
use super::*;

wrap_task! {
    struct Batch { count: usize }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                let Some(shell)=slot else { return };
                if EXIT.get() || shell.shutdown_request.is_some(){ return; }
                if shell.live.values().any(|p|p.loading) {
                    schedule(self.count);
                    return;
                }
                let index=shell.session.tabs.len()+1;
                if index<=self.count {
                    if let Some(base)=shell.start.strip_suffix("?tab=1"){
                        shell.session.new_tab(format!("{base}?tab={index}"));
                        shell.show();
                        schedule(self.count);
                    }
                } else {
                    shell.window.set_title(Some(&CefString::from("Loaded ready")));
                }
            });
        }
    }
}

fn schedule(count: usize) {
    post_delayed_task(ThreadId::UI, Some(&mut Batch::new(count)), 40);
}

pub(super) fn start() {
    if let Some(n) = std::env::var("RUST_BROWSER_BENCH")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        && (1..=100).contains(&n)
    {
        schedule(n);
    }
}
