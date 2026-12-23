<div align="center">

# Fluxit Copier

[English](../../README.md) · [Español](README.es.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [Italiano](README.it.md) · [Português (Brasil)](README.pt-BR.md) · [Polski](README.pl.md) · [日本語](README.ja.md) · **简体中文**

</div>

**复制并验证文件。保护原始文件。**

Fluxit Copier 是面向 Windows 11 x64 的免费开源文件复制工具。离线运行，无需安装，使用 BLAKE3 验证复制内容，默认不覆盖已有文件。

> 本快速指南为机器翻译，尚待审校。详细手册以英语为准。不声明应用界面已本地化。

## 下载

最新公开版本为预发布 0.1.0 Beta 3，尚无稳定版。请使用已备份的文件测试。该版本使用 Direct3D 12，且未签名。

[Beta 3 发布说明](https://github.com/SeanShaffer88/Fluxit-Copier/releases/tag/v0.1.0-beta.3)

- [Windows 便携 ZIP](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/Fluxit-0.1.0-beta.3-Windows-x64.zip)
- [SHA-256 校验文件](https://github.com/SeanShaffer88/Fluxit-Copier/releases/download/v0.1.0-beta.3/SHA256SUMS.txt)

仅从官方 GitHub 发布页面下载，并将 SHA-256 与发布的校验值比较。哈希匹配验证文件完整性，而非独立认证发布者。不要自动绕过 Windows 警告；无法核实文件或来源时请停止。

## 安全复制

1. 将 ZIP 解压到本地文件夹，并保持 `copycrate.exe` 与 `copycrate-desktop.exe` 在同一目录。打开后者，当前版本仍使用旧的可执行文件名。
2. 添加文件/文件夹，选择已有目标目录，使用 **Preview transfer** 进行不写入的预览。
3. **Copy and verify** 验证临时文件后提交复制。若目标名称已被占用，将报告冲突，而不是覆盖。
4. **Skip this file** 跳过当前文件并继续其余文件。Pause 和 Stop 为协作式操作，关闭前等待结果。
5. 修复错误后选择 **Retry unresolved**；已成功的项目不会重新复制或验证。通过 Advanced > Recovery files 一起保存队列与报告，之后可以重新打开并检查，不会自动开始复制。

可选资源管理器 Send To 快捷方式仅打开选定路径以便检查。不启动复制、不选择目标，也不替换 Windows Copy/Move 默认行为。移动便携程序前请移除快捷方式。

## 命令行

```powershell
copycrate.exe --source "C:\Test\Input folder" --destination "D:\Test\Output" --preview
```

移除 `--preview` 开始复制。按需重复 `--source` 或 `--destination`。CLI 支持 JSON 队列、报告与匹配报告中的失败行重试。

## 限制

仅复制：不移动文件、不替换已有文件，关闭后不能从中断文件内部继续。队列/报告包含本地路径，应保持私密。拒绝链接、junction、重解析点、NTFS 命名数据流和不支持的存储属性；ACL、所有者及其他元数据不在认证范围。请查阅 NTFS 保真说明；本工具并非已认证的备份或同步工具。

Beta 3 通过实际 Explorer、复制/冲突、仅失败恢复及 100% 键盘测试。125%、150%、175% 下验证不写入预览与焦点。200% 时主要控件在测试环境内可显示；完整键盘操作与讲述人未认证。

[桌面指南（英语）](../DESKTOP.md) · [NTFS 保真说明](../NTFS-FIDELITY.md) · [完整手册](../../README.md) · [路线图](../../ROADMAP.md) · [MIT](../../LICENSE)

<!-- Source: Fluxit Copier main daad7b9d019f62711935861b230cf3fad463d6aa and README pilot; machine translated, review pending. -->
