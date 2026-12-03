# fork开发约定

- 编译和测试时，如果存在 `.cache/development-machine.md`，按其中配置选择执行环境、同步入口和工具说明。
- 代码修改过程中的流水账，不要记录到仓库的md文件中。
- 上游 `.github/workflows/rust-release.yml` 已拆分为 `rust-release-linux.yml`、`rust-release-macos.yml` 和 `rust-release-windows.yml`；合入上游该文件的修改时，需要同步修改这三个流水线。
