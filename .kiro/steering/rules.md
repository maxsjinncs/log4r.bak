---
inclusion: always
---
<!------------------------------------------------------------------------------------
   Add rules to this file or a short description and have Kiro refine them for you.
   
   Learn about inclusion modes: https://kiro.dev/docs/steering/#inclusion-modes
-------------------------------------------------------------------------------------> 
- Always respond in Chinese-simplified
- 所有 Markdown 文档（.md 文件）保持模板原有的英文标题，标题下的正文内容 (除了代码标识符保持英文以外) 默认使用简体中文，除非文件名包含 "EN" 或 "english"
- 代码逻辑用英文, 注释用中文
- 每次添加/更新 Rust crate 依赖时，使用 crates.io 网站查询最新发布版本，并在 Cargo.toml 中将版本号格式更改为简洁的 主版本.次版本 格式（如1.85.1 → 1.85）, 允许补丁更新
- 生成的 README.md 需要生成简体中文和英文两个版本
- git 提交的信息使用中文，使用 conventional commit 格式
