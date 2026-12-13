fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        // GPUI 的 Windows 后端用 LoadImage(模块句柄, 1) 读窗口图标，
        // 所以资源 ID 必须是 1，才能同时得到 exe 图标和标题栏图标。
        res.set_icon("assets/yOtherTray.ico");
        res.set("FileDescription", "Windows 11 其他系统托盘图标管理工具");
        res.set("ProductName", "yOtherTray");
        res.set("OriginalFilename", "yOtherTray.exe");
        res.set("FileVersion", "0.1.0.0");
        res.set("ProductVersion", "0.1.0.0");
        res.compile().expect("编译图标资源失败");
    }
}
