//! The watch for the program that shows the tray icons, against a stand-in for the session bus: a
//! D-Bus server of GLib on a socket in a temporary folder.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk::gio::prelude::*;
use gtk::gio::{self, DBusConnection, DBusConnectionFlags, DBusMessage, DBusServer};
use gtk::glib;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::{TrayEvent, platform};

const HOST: &str = "org.kde.StatusNotifierWatcher";
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";

/// What a connection and a watch ask of the bus.
const METHODS: &str = r#"<node><interface name="org.freedesktop.DBus">
<method name="Hello"><arg type="s" direction="out"/></method>
<method name="AddMatch"><arg type="s" direction="in"/></method>
<method name="RemoveMatch"><arg type="s" direction="in"/></method>
<method name="GetNameOwner"><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
</interface></node>"#;

/// A session bus on which only the tray host can have a name.
struct Bus {
    server: DBusServer,
    /// The app's connection, as the bus sees it.
    app: Rc<RefCell<Option<DBusConnection>>>,
    owner: Rc<RefCell<String>>,
    _folder: tempfile::TempDir,
}

impl Bus {
    /// A bus on which `owner` has the name of the tray host; nobody has it when that is empty.
    fn new(owner: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let server = DBusServer::new_sync(
            &format!("unix:path={}", folder.path().join("bus").display()),
            gio::DBusServerFlags::NONE,
            &gio::dbus_generate_guid(),
            None,
            gio::Cancellable::NONE,
        )
        .unwrap();
        let app = Rc::new(RefCell::new(None));
        let owner = Rc::new(RefCell::new(owner.to_owned()));
        let (seen, named) = (Rc::clone(&app), Rc::clone(&owner));
        server.connect_new_connection(move |_, connection| {
            answer_calls(connection, Rc::clone(&named));
            seen.replace(Some(connection.clone()));
            true
        });
        server.start();
        Self {
            server,
            app,
            owner,
            _folder: folder,
        }
    }

    async fn connect(&self) -> DBusConnection {
        let flags = DBusConnectionFlags::AUTHENTICATION_CLIENT
            | DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
        DBusConnection::for_address_future(&self.server.client_address(), flags, None)
            .await
            .unwrap()
    }

    /// Gives the name of the tray host to `new`.
    fn hand_over(&self, new: &str) {
        let old = self.owner.replace(new.to_owned());
        let signal = DBusMessage::new_signal(BUS_PATH, BUS, "NameOwnerChanged");
        signal.set_sender(Some(BUS));
        signal.set_body(&(HOST, old, new).to_variant());
        let app = self.app.borrow();
        let flags = gio::DBusSendMessageFlags::NONE;
        app.as_ref().unwrap().send_message(&signal, flags).unwrap();
    }
}

fn answer_calls(connection: &DBusConnection, owner: Rc<RefCell<String>>) {
    let methods = gio::DBusNodeInfo::for_xml(METHODS).unwrap();
    let methods = methods.lookup_interface(BUS).unwrap();
    connection
        .register_object(BUS_PATH, &methods)
        .method_call(move |_, _, _, _, method, _, call| {
            let owner = owner.borrow();
            match method {
                "Hello" => call.return_value(Some(&(":1.7",).to_variant())),
                "GetNameOwner" if owner.is_empty() => {
                    call.return_dbus_error("org.freedesktop.DBus.Error.NameHasNoOwner", "nobody");
                }
                "GetNameOwner" => call.return_value(Some(&(owner.as_str(),).to_variant())),
                _ => call.return_value(None),
            }
        })
        .build()
        .unwrap();
}

/// The next report, while the main loop of the tray thread runs.
async fn next(reports: &mut UnboundedReceiver<TrayEvent>) -> String {
    let report = glib::future_with_timeout(Duration::from_secs(5), reports.recv());
    format!("{:?}", report.await.expect("a report comes").unwrap())
}

#[test]
fn the_app_hears_whether_the_desktop_shows_tray_icons() {
    glib::MainContext::default().block_on(async {
        let bus = Bus::new("");
        let (events, mut reports) = unbounded_channel();
        platform::watch_name(Ok(bus.connect().await), &events);
        assert_eq!(next(&mut reports).await, "HostGone");
        bus.hand_over(":1.9");
        assert_eq!(next(&mut reports).await, "HostFound");
        bus.hand_over("");
        assert_eq!(next(&mut reports).await, "HostGone");
        // The watch goes on, but the end of the tray thread closes the channel all the same.
        drop(events);
        assert!(reports.recv().await.is_none());

        let bus = Bus::new(":1.9");
        let (events, mut reports) = unbounded_channel();
        platform::watch_name(Ok(bus.connect().await), &events);
        assert_eq!(next(&mut reports).await, "HostFound");

        let no_bus = glib::Error::new(gio::IOErrorEnum::NotFound, "no session bus");
        platform::watch_name(Err(no_bus), &events);
        assert_eq!(next(&mut reports).await, "HostGone");
    });
}
