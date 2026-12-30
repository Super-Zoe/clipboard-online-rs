// 嵌入 app.ico 为 PE 资源（文件资源管理器显示 exe 图标读此资源）
fn main() {
    embed_resource::compile("resources.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("failed to embed resource");
}
