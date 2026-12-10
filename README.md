# rsut

Rust のビルドキャッシュ整理、GitHub 自動ビルド、アプリ管理をまとめた小さな CLI ツールです。
外部クレートへの依存はなく、Windows / Linux / macOS で `cargo build --release` だけでビルドできます。

## 何ができるか

| やりたいこと | コマンド |
| --- | --- |
| 溜まった `target` を掃除する | `rsut clean <path> --keep 1` |
| 一定容量・一定日数を超えた Rust キャッシュを自動削除 | `rsut cache --max 10G --days 14` |
| GitHub の URL を貼って自動ビルド・リリース・配置 | `rsut build <github-url> --out DIR` |
| 定期的に更新を確認して自動更新 | `rsut monitor --interval 60` / `rsut update` |
| 不要なアプリの削除 | `rsut apps <dir> --keep a,b` |
| 危険なコードの検出 | `rsut scan <path>` |
| 通知のテスト | `rsut notify-test` |

## セットアップ

ビルド済みバイナリは [Releases](https://github.com/appipinopi/rsut/releases) から取得できます。

| OS | ファイル |
| --- | --- |
| Windows | `rsut-windows-x86_64.exe` |
| macOS | `rsut-macos-arm64` / `rsut-macos-x86_64` |
| Linux | `rsut-linux-x86_64` / `rsut-linux-aarch64` |

自分でビルドする場合:

```sh
git clone https://github.com/appipinopi/rsut.git
cd rsut
cargo build --release
# 生成物: target/release/rsut (Windows は rsut.exe)
```

`build` / `update` でリリースまで行う場合のみ [GitHub CLI](https://cli.github.com/) と `git` が必要です。

## GUI

引数なしで起動するとデスクトップウィンドウが開きます（`rsut gui` でも可）。

```sh
rsut
```

| タブ | できること |
| --- | --- |
| Clean | フォルダを指定して `target` をスキャン・削除（残す件数も指定） |
| Rust cache | サイズ上限・日数を指定してキャッシュを整理 |
| Build | GitHub URL を貼って clone → スキャン → ビルド → リリース → 配置 |
| Updater | 監視するリポジトリの追加・削除、今すぐ更新確認 |
| Apps | インストール先の一覧、選択したものを削除 |
| Settings | 上限サイズ・日数・通知・危険コードの扱いを変更 |

処理はすべてバックグラウンドで動くので、重いビルド中でも画面は固まりません。
実行内容は下部の出力欄に流れます。

GUI を含めずにビルドしたい場合:

```sh
cargo build --release --no-default-features
```

## 使い方

### 過去ビルドの整理

```sh
rsut clean ~/projects --keep 1
```

プロジェクトツリー内の `target` を新しい順に並べ、最新 `--keep` 件だけ残して残りを削除します。

### Rust キャッシュの整理

```sh
rsut cache --max 10G --days 14
```

`~/.cargo/registry`、`~/.cargo/git`、`~/.rustup/downloads` を対象に、

1. `--days` より古いファイルを削除し、
2. それでも `--max` を超えていれば、古いものから削除します。

インストール済みの rustup ツールチェーン (`~/.rustup/toolchains`) は壊さないよう対象外です。

### GitHub URL からビルド・リリース・配置

```sh
rsut build https://github.com/owner/repo --out ~/apps
```

リポジトリを `~/.rsut/repos/<repo>` に clone（2回目以降は pull）し、
安全性スキャン → `cargo build --release` → `gh release create` → 出来たバイナリを `--out`（省略時 `~/.rsut/bin`）へコピーします。

### 更新チェックと自動更新

```sh
rsut update                      # 設定済みリポジトリを確認して更新
rsut update https://github.com/owner/repo   # 監視対象に追加して更新
rsut monitor --interval 60       # 60分ごとに自動で確認・更新
```

`git ls-remote` でリモートの最新コミットを比較し、**変更があるときだけ**ビルドします。

### 危険なコードの扱い

`scan` / `build` / `update` は `build.rs` やスクリプトに含まれる危険なパターン
(`curl ... | sh`、`rm -rf /` など) を検出します。通常の `unsafe` や `token` といった単語は誤検出しないよう判定から外しています。

検出時の動作は `unsafe_code_policy` で切り替えます。

| 値 | 動作 |
| --- | --- |
| `quarantine`（既定） | 該当ファイルを `<repo>/.rsut-quarantine` へ退避してビルド継続 |
| `abort` | ビルドを中止 |
| `ignore` | 警告のみ |

`update`（自動更新）では、危険なコードがあるリポジトリは**ビルドせず通知のみ**行います。

### アプリ管理

```sh
rsut apps ~/apps              # 一覧とサイズを表示
rsut apps ~/apps --keep a,b   # a,b 以外を削除
```

### 通知

ビルド成功・失敗・更新・ブロック時に通知します。

- Windows: トースト通知
- macOS: `osascript`
- Linux: `notify-send`（無い場合はログのみ）

すべての通知は `~/.rsut/notifications.log` にも記録されます。通知は `rsut config notify_enabled false` で無効化できます。

## 設定

`~/.rsut/state.json` に保存されます。`rsut config` で確認、`rsut config <key> <value>` で変更します。

| キー | 既定値 | 説明 |
| --- | --- | --- |
| `max_cache_bytes` | `10G` | キャッシュの上限サイズ |
| `cache_days` | `14` | この日数より古いキャッシュを削除 |
| `app_retain` | `2` | 保持するビルド数 |
| `check_interval_minutes` | `60` | `monitor` の確認間隔 |
| `auto_update` | `true` | 更新時に自動ビルドするか |
| `unsafe_code_policy` | `quarantine` | 危険コード検出時の動作 |
| `notify_enabled` | `true` | 通知の有効/無効 |

## 構成

```
src/
  main.rs       エントリポイント
  args.rs       コマンドライン解析と各コマンド
  cleanup.rs    target / キャッシュの整理
  github.rs     clone・ビルド・リリース・更新判定
  security.rs   危険コードのスキャンと隔離
  appmgr.rs     アプリ一覧と削除
  notify.rs     デスクトップ通知
  scheduler.rs  定期的な更新確認
  config.rs     設定の保存と読み込み
  json.rs       依存なしの JSON パーサ
  util.rs       サイズ計算・ファイル操作・SHA-256
```

## ライセンス

MIT
