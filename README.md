# CraftDock

Windows 向けの Minecraft サーバー管理デスクトップアプリです。ターミナル操作なしで、Java 版・統合版（Bedrock）サーバーの作成・起動・外部公開・MOD/アドオン管理ができます。

## 主な機能

- **複数インスタンス管理**（同時起動なし・1インスタンスずつ起動）
  - Java 版: `Vanilla` / `Paper` / `Fabric` / `Forge` / `NeoForge`
  - 統合版: `Bedrock Dedicated Server`
  - ポート番号の変更、インスタンス複製・アーカイブ圧縮/復元
- **Java 自動管理**: Adoptium（Eclipse Temurin）から必要なバージョン（8 / 17 / 21 / 25）を自動取得
- **MOD / プラグイン / アドオン管理**
  - Modrinth / CurseForge 検索・バージョン指定インストール
  - MODパック（`.mrpack` / CurseForge `.zip`）インポート
  - クライアント限定 `.jar` の自動判別・クライアント配布用 ZIP 出力
  - Paper 向け GeyserMC + Floodgate ワンクリック導入
  - 統合版アドオン（`.mcaddon` / `.mcpack` / `.zip`）導入・ワールド反映・有効/無効切替
- **共有ライブラリ**: MOD・サーバー JAR・ローダー・Java ランタイム・設定テンプレートをインスタンス間で共有
- **外部公開連携**: Porthole / playit.gg 対応
- **バックアップ & 通知**: ワールド/設定の ZIP バックアップ（最大10世代）、Discord Webhook 通知
- **クラッシュ解析**: 致命的エラー検知時の自動停止と原因表示

## 動作環境

- Windows 10 / 11 (x64)
- WebView2 ランタイム

## インストール

[Releases](https://github.com/syou11111/craftdock/releases) から `CraftDock_0.1.0_x64-setup.exe`（NSIS）または `CraftDock_0.1.0_x64_ja-JP.msi` をダウンロードして実行してください。

## 開発・ビルド

必要環境: Node.js, Rust, Visual Studio Build Tools

```powershell
npm.cmd install
npm.cmd run tauri dev
```

リリースビルド:

```powershell
npm.cmd run tauri build
```

## データ保存先

`%LOCALAPPDATA%\CraftDock\`
