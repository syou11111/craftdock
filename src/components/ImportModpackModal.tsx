import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, FolderArchive, KeyRound, X } from "lucide-react";
import { api, onSetupProgress } from "../api";
import {
  SERVER_TYPE_LABEL,
  type ImportModpackResult,
  type ModpackPreview,
  type SetupProgressEvent,
  type SystemMemoryInfo,
} from "../types";

interface ImportModpackModalProps {
  systemMemory: SystemMemoryInfo;
  onClose: () => void;
  onImported: (result: ImportModpackResult) => void;
}

export function ImportModpackModal({
  systemMemory,
  onClose,
  onImported,
}: ImportModpackModalProps) {
  const [filePath, setFilePath] = useState("");
  const [preview, setPreview] = useState<ModpackPreview | null>(null);
  const [name, setName] = useState("");
  const [port, setPort] = useState(25565);
  const [memoryMb, setMemoryMb] = useState(
    Math.max(systemMemory.recommendedMb || 4096, 4096)
  );
  const [autoBackup, setAutoBackup] = useState(true);
  const [eulaAccepted, setEulaAccepted] = useState(false);

  const [hasCfKey, setHasCfKey] = useState(false);
  const [cfKeyInput, setCfKeyInput] = useState("");

  const [importing, setImporting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState<SetupProgressEvent>({
    stage: "init",
    message: "準備中...",
    percent: 0,
  });
  const [completed, setCompleted] = useState<ImportModpackResult | null>(null);

  useEffect(() => {
    api.getAppConfig().then((cfg) => {
      const has = Boolean(cfg.curseforgeApiKey && cfg.curseforgeApiKey.trim());
      setHasCfKey(has);
      setCfKeyInput(cfg.curseforgeApiKey ?? "");
    });
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    onSetupProgress((p) => setProgress(p)).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  const maxSliderMb = Math.max(
    4096,
    Math.min(16384, Math.floor((systemMemory.totalMb * 0.75) / 512) * 512)
  );

  const handlePickFile = async () => {
    setError(null);
    try {
      const selected = await api.pickModpackFile();
      if (!selected) return;
      setFilePath(selected);
      const info = await api.inspectModpack(selected);
      setPreview(info);
      setName(info.name);
    } catch (e) {
      setPreview(null);
      setError(String(e));
    }
  };

  const handleSaveCfKey = async () => {
    const trimmed = cfKeyInput.trim();
    if (!trimmed) return;
    try {
      const current = await api.getAppConfig();
      await api.saveAppConfig({
        ...current,
        curseforgeApiKey: trimmed,
      });
      setHasCfKey(true);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  };

  const needsCfKey = Boolean(preview?.requiresCurseforgeKey && !hasCfKey);
  const canImport =
    preview !== null &&
    name.trim().length > 0 &&
    eulaAccepted &&
    !needsCfKey &&
    !importing;

  const handleImport = async () => {
    if (!canImport) return;
    setError(null);
    setImporting(true);
    setProgress({ stage: "start", message: "読み込み中...", percent: 2 });
    try {
      const res = await api.importModpack({
        filePath,
        name: name.trim(),
        port,
        memoryMb,
        autoBackup,
        eulaAccepted: true,
      });
      if (res.manualMods.length > 0 || res.skippedAssets.length > 0) {
        setCompleted(res);
        setImporting(false);
      } else {
        onImported(res);
      }
    } catch (e) {
      setError(String(e));
      setImporting(false);
    }
  };

  return (
    <div className="modal-backdrop">
      <div className="modal">
        <div className="modal-header">
          <h2>Modパック読み込み</h2>
          <button
            type="button"
            className="btn btn-sm"
            disabled={importing}
            onClick={completed ? () => onImported(completed) : onClose}
            aria-label="閉じる"
          >
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {error && <div className="banner banner-error">{error}</div>}

          {completed ? (
            <>
              <div className="banner banner-success">
                <span>
                  導入完了: {completed.installedMods} 件
                  {completed.modrinthFallbackMods > 0
                    ? `（うち Modrinth から自動取得: ${completed.modrinthFallbackMods} 件）`
                    : ""}
                </span>
              </div>

              {completed.manualMods.length > 0 && (
                <div className="field">
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 8,
                    }}
                  >
                    <label>手動取得が必要な Mod ({completed.manualMods.length})</label>
                    {completed.manualMods.filter((m) => m.url).length >= 2 && (
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={async () => {
                          for (const m of completed.manualMods) {
                            if (m.url) {
                              await openUrl(m.url);
                            }
                          }
                        }}
                      >
                        <ExternalLink size={12} />
                        すべて開く
                      </button>
                    )}
                  </div>
                  <div
                    className="eula-box"
                    style={{
                      maxHeight: 220,
                      overflowY: "auto",
                      gap: 8,
                    }}
                  >
                    {completed.manualMods.map((m, i) => (
                      <div
                        key={`${m.filename}-${i}`}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          gap: 10,
                          fontSize: 12,
                        }}
                      >
                        <span
                          style={{
                            fontFamily: "var(--font-mono)",
                            wordBreak: "break-all",
                            color: "var(--text-primary)",
                          }}
                        >
                          {m.filename}
                        </span>
                        {m.url && (
                          <button
                            type="button"
                            className="btn btn-sm"
                            style={{ flexShrink: 0 }}
                            onClick={() => openUrl(m.url!)}
                          >
                            <ExternalLink size={12} />
                            ダウンロード
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {completed.skippedAssets.length > 0 && (
                <div className="field">
                  <label>
                    スキップされたシェーダー／リソースパック等 ({completed.skippedAssets.length})
                  </label>
                  <div
                    className="eula-box"
                    style={{
                      maxHeight: 160,
                      overflowY: "auto",
                      fontFamily: "var(--font-mono)",
                      fontSize: 12,
                    }}
                  >
                    {completed.skippedAssets.map((s, i) => (
                      <div key={`${s}-${i}`}>{s}</div>
                    ))}
                  </div>
                </div>
              )}
            </>
          ) : importing ? (
            <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: "16px 0" }}>
              <div style={{ fontWeight: 600 }}>{progress.message}</div>
              <div className="progress-track">
                <div
                  className="progress-fill"
                  style={{ width: `${progress.percent}%` }}
                />
              </div>
              <div style={{ fontSize: 12, color: "var(--text-muted)" }}>
                {progress.percent}%
              </div>
            </div>
          ) : (
            <>
              <div className="field">
                <label>ファイル (.mrpack / CurseForge .zip)</label>
                <div className="webhook-row">
                  <input type="text" value={filePath} readOnly placeholder="未選択" />
                  <button type="button" className="btn" onClick={handlePickFile}>
                    <FolderArchive size={15} />
                    選択
                  </button>
                </div>
              </div>

              {preview && (
                <>
                  <div className="eula-box" style={{ gap: 6 }}>
                    <div style={{ fontWeight: 700, color: "var(--text-primary)" }}>
                      {preview.name}
                    </div>
                    <div style={{ display: "flex", gap: 10, flexWrap: "wrap", fontSize: 12.5 }}>
                      <span className="badge">
                        {preview.format === "modrinth" ? "Modrinth" : "CurseForge"}
                      </span>
                      <span className="badge">
                        {SERVER_TYPE_LABEL[preview.serverType]}
                      </span>
                      <span className="badge">{preview.mcVersion}</span>
                      <span className="badge">{preview.fileCount} files</span>
                    </div>
                  </div>

                  {needsCfKey && (
                    <div className="field">
                      <label style={{ display: "flex", alignItems: "center", gap: 6 }}>
                        <KeyRound size={14} color="var(--accent)" />
                        CurseForge API キー
                      </label>
                      <div className="webhook-row">
                        <input
                          type="password"
                          value={cfKeyInput}
                          onChange={(e) => setCfKeyInput(e.target.value)}
                          placeholder="API キー"
                        />
                        <button type="button" className="btn btn-primary" onClick={handleSaveCfKey}>
                          保存
                        </button>
                      </div>
                      <a
                        href="https://console.curseforge.com/"
                        target="_blank"
                        rel="noreferrer"
                        style={{ fontSize: 12 }}
                      >
                        https://console.curseforge.com/
                      </a>
                    </div>
                  )}

                  <div className="form-grid">
                    <div className="field">
                      <label>サーバー名</label>
                      <input
                        type="text"
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                      />
                    </div>
                    <div className="field">
                      <label>ポート</label>
                      <input
                        type="number"
                        min={1024}
                        max={65535}
                        value={port}
                        onChange={(e) => setPort(Number(e.target.value) || 25565)}
                      />
                    </div>
                  </div>

                  <div className="field">
                    <label>
                      メモリ割り当て: <strong>{memoryMb} MB</strong>
                    </label>
                    <div className="range-row">
                      <span style={{ fontSize: 12, color: "var(--text-muted)" }}>
                        1024 MB
                      </span>
                      <input
                        type="range"
                        min={1024}
                        max={maxSliderMb}
                        step={512}
                        value={Math.min(Math.max(memoryMb, 1024), maxSliderMb)}
                        onChange={(e) => setMemoryMb(Number(e.target.value))}
                      />
                      <span style={{ fontSize: 12, color: "var(--text-muted)" }}>
                        {maxSliderMb} MB
                      </span>
                    </div>
                  </div>

                  <label className="toggle-row">
                    <input
                      type="checkbox"
                      checked={autoBackup}
                      onChange={(e) => setAutoBackup(e.target.checked)}
                    />
                    <span>起動前に自動バックアップ</span>
                  </label>

                  <label className="toggle-row">
                    <input
                      type="checkbox"
                      checked={eulaAccepted}
                      onChange={(e) => setEulaAccepted(e.target.checked)}
                    />
                    <span>
                      <a
                        href="https://aka.ms/MinecraftEULA"
                        target="_blank"
                        rel="noreferrer"
                      >
                        Minecraft EULA
                      </a>{" "}
                      に同意する
                    </span>
                  </label>
                </>
              )}
            </>
          )}
        </div>

        <div className="modal-footer">
          <div className="modal-footer-right">
            {completed ? (
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => onImported(completed)}
              >
                完了
              </button>
            ) : (
              <>
                <button
                  type="button"
                  className="btn"
                  disabled={importing}
                  onClick={onClose}
                >
                  キャンセル
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!canImport}
                  onClick={handleImport}
                >
                  {importing ? "読み込み中..." : "読み込む"}
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
