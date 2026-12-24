/// Runs `task`, which sends the page an event, in the order the calls came.
pub fn post(task: impl FnOnce() + Send + 'static) {
    // Tauri's own queue stands still while GTK's file dialog shows an error; GLib's does not.
    #[cfg(target_os = "linux")]
    glib::MainContext::default().invoke_with_priority(glib::Priority::DEFAULT, task);
    #[cfg(not(target_os = "linux"))]
    task();
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::sync::mpsc;

    #[test]
    fn tasks_of_other_threads_run_in_order_in_a_nested_loop() {
        let context = glib::MainContext::default();
        let _main = context.acquire().unwrap();
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || {
            for n in 0..100 {
                let tell = tell.clone();
                super::post(move || tell.send(n).unwrap());
            }
        })
        .join()
        .unwrap();
        assert!(told.try_recv().is_err(), "ran off the main thread");
        // As GTK's error dialog does: a loop inside a callback of the main one.
        let nested = context.clone();
        let (left, heard) = mpsc::channel();
        glib::source::idle_add_local_full(glib::Priority::HIGH, move || {
            while nested.iteration(false) {}
            left.send(told.try_iter().collect::<Vec<_>>()).unwrap();
            glib::ControlFlow::Break
        });
        context.iteration(false);
        assert_eq!(heard.try_recv().unwrap(), (0..100).collect::<Vec<_>>());
    }
}
