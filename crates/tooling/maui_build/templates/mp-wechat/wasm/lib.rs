use crate::ui;
use maui_platform::mp_wechat;

impl mp_wechat::Page for ui::Counter {}

mp_wechat::entry!(ui::Counter, crate::maui_register_plugins);
