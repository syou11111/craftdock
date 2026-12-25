import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { api, onSetupProgress } from "../api";
import {
  SERVER_TYPE_LABEL,
  type InstanceConfig,
  type ServerType,
  type SetupProgressEvent,
  type SystemMemoryInfo,
  type VersionItem,
} from "../types";

interface CreateInstanceModalProps {
  systemMemory: SystemMemoryInfo;
  onClose: () => void;
  onCreated: (instance: InstanceConfig) => void;
}

const SERVER_TYPES: { id: ServerType; desc: string }[] = [
  { id: "vanilla", desc: "公式" },
  { id: "paper", desc: "プラグイン対応" },
  { id: "fabric", desc: "Mod 対応" },
  { id: "forge", desc: "Mod 対応" },
  { id: "neoforge", desc: "Mod 対応" },
  { id: "bedrock", desc: "統合版 (BDS)" },
];

export function CreateInstanceModal({
  systemMemory,
  onClose,
  onCreated,
}: CreateInstanceModalProps) {
  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [name, setName] = useState("");
  const [serverType, setServerType] = useState<ServerType>("vanilla");
  const [versions, setVersions] = useState<VersionItem[]>([]);
  const [versionsLoading, setVersionsLoading] = useState(false);
  const [versionsError, setVersionsError] = useState<string | null>(null);
  const [mcVersion, setMcVersion] = useState("");
  const [loaderVersions, setLoaderVersions] = useState<string[]>([]);
  const [loaderLoading, setLoaderLoading] = useState(false);
  const [loaderVersion, setLoaderVersion] = useState("");

  const [difficulty, setDifficulty] = useState("normal");
  const [gamemode, setGamemode] = useState("survival");
  const [maxPlayers, setMaxPlayers] = useState(10);
  const [port, setPort] = useState(25565);
  const [memoryMb, setMemoryMb] = useState(systemMemory.recommendedMb || 2048);
  const [autoBackup, setAutoBackup] = useState(true);
  const [eulaAccepted, setEulaAccepted] = useState(false);

  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState<SetupProgressEvent>({
    stage: "init",
    message: "準備中...",
    percent: 0,
  });

  useEffect(() => {
    let active = true;
    setVersionsLoading(true);
    setVersionsError(null);
    setVersions([]);
    setMcVersion("");
    api
      .listMcVersions(serverType)
      .then((list) => {
        if (!active) return;
        setVersions(list);
        if (list.length > 0) {
          setMcVersion(list[0].id);
        }
      })
      .catch((e) => {
        if (!active) return;
        setVersionsError(String(e));
      })
      .finally(() => {
        if (active) setVersionsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [serverType]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    onSetupProgress((p) => setProgress(p)).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, []);

  const isModLoader =
    serverType === "fabric" ||
    serverType === "forge" ||
    serverType === "neoforge";
  const isBedrock = serverType === "bedrock";

  useEffect(() => {
    setPort(serverType === "bedrock" ? 19132 : 25565);
  }, [serverType]);

  useEffect(() => {
    if (!isModLoader || !mcVersion) {
      setLoaderVersions([]);
      setLoaderVersion("");
      return;
    }
    let active = true;
    setLoaderLoading(true);
    setLoaderVersions([]);
    setLoaderVersion("");
    api
      .listLoaderVersions(serverType, mcVersion)
      .then((list) => {
        if (!active) return;
        setLoaderVersions(list);
        if (list.length > 0) {
          setLoaderVersion(list[0]);
        }
      })
      .catch(() => {
        if (!active) return;
        setLoaderVersions([]);
      })
      .finally(() => {
        if (active) setLoaderLoading(false);
      });
    return () => {
      active = false;
    };
  }, [isModLoader, serverType, mcVersion]);

  const selectedVersionInfo = versions.find((v) => v.id === mcVersion);
  const maxSliderMb = Math.max(
    4096,
    Math.min(16384, Math.floor((systemMemory.totalMb * 0.75) / 512) * 512)
  );

  const canGoStep2 =
    name.trim().length > 0 && mcVersion.length > 0 && !versionsLoading;

  const handleCreate = async () => {
    if (!eulaAccepted) return;
    setError(null);
    setCreating(true);
    setProgress({ stage: "start", message: "セットアップ中...", percent: 2 });
    try {
      const created = await api.createInstance({
        name: name.trim(),
        serverType,
        mcVersion,
        port,
        memoryMb,
        autoBackup,
        eulaAccepted: true,
        difficulty,
        gamemode,
        maxPlayers,
        loaderVersion: isModLoader && loaderVersion ? loaderVersion : null,
      });
      onCreated(created);
    } catch (e) {
      setError(String(e));
      setCreating(false);
    }
  };

  return (
    <div className="modal-backdrop">
      <div className="modal">
        <div className="modal-header">
          <h2>新規サーバー作成</h2>
          <button
            type="button"
            className="btn btn-sm"
            disabled={creating}
            onClick={onClose}
            aria-label="閉じる"
          >
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          <div className="wizard-steps">
            <div className={`wizard-step ${step === 1 ? "active" : step > 1 ? "done" : ""}`}>
              1. 種類・バージョン
            </div>
            <div className={`wizard-step ${step === 2 ? "active" : step > 2 ? "done" : ""}`}>
              2. 基本設定
            </div>
            <div className={`wizard-step ${step === 3 ? "active" : ""}`}>
              3. EULA
            </div>
          </div>

          {error && <div className="banner banner-error">{error}</div>}

          {creating ? (
            <div
              style={{
                display: "flex",
                flexDirection: "column",
                gap: 12,
                padding: "16px 0",
              }}
            >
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
          ) : step === 1 ? (
            <>
              <div className="field">
                <label>サーバー名</label>
                <input
                  type="text"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  autoFocus
                />
              </div>

              <div className="field">
                <label>種類</label>
                <div className="type-selector">
                  {SERVER_TYPES.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      className={`type-card ${serverType === t.id ? "selected" : ""}`}
                      onClick={() => setServerType(t.id)}
                    >
                      <strong>{SERVER_TYPE_LABEL[t.id]}</strong>
                      <span>{t.desc}</span>
                    </button>
                  ))}
                </div>
              </div>

              <div className="field">
                <label>バージョン</label>
                {versionsLoading ? (
                  <div className="field-hint">取得中...</div>
                ) : versionsError ? (
                  <div className="banner banner-error">{versionsError}</div>
                ) : (
                  <select
                    value={mcVersion}
                    onChange={(e) => setMcVersion(e.target.value)}
                  >
                    {versions.map((v) => (
                      <option key={v.id} value={v.id}>
                        {isBedrock ? v.id : `${v.id} (Java ${v.requiredJava})`}
                      </option>
                    ))}
                  </select>
                )}
              </div>

              {isModLoader && mcVersion && (
                <div className="field">
                  <label>{SERVER_TYPE_LABEL[serverType]} バージョン</label>
                  {loaderLoading ? (
                    <div className="field-hint">取得中...</div>
                  ) : loaderVersions.length === 0 ? (
                    <div className="field-hint">最新を自動選択</div>
                  ) : (
                    <select
                      value={loaderVersion}
                      onChange={(e) => setLoaderVersion(e.target.value)}
                    >
                      {loaderVersions.map((lv) => (
                        <option key={lv} value={lv}>
                          {lv}
                        </option>
                      ))}
                    </select>
                  )}
                </div>
              )}
            </>
          ) : step === 2 ? (
            <div className="form-grid">
              <div className="field">
                <label>難易度</label>
                <select
                  value={difficulty}
                  onChange={(e) => setDifficulty(e.target.value)}
                >
                  <option value="peaceful">ピースフル</option>
                  <option value="easy">イージー</option>
                  <option value="normal">ノーマル</option>
                  <option value="hard">ハード</option>
                </select>
              </div>

              <div className="field">
                <label>ゲームモード</label>
                <select
                  value={gamemode}
                  onChange={(e) => setGamemode(e.target.value)}
                >
                  <option value="survival">サバイバル</option>
                  <option value="creative">クリエイティブ</option>
                  <option value="adventure">アドベンチャー</option>
                </select>
              </div>

              <div className="field">
                <label>最大人数</label>
                <input
                  type="number"
                  min={1}
                  max={100}
                  value={maxPlayers}
                  onChange={(e) =>
                    setMaxPlayers(Math.max(1, Number(e.target.value) || 10))
                  }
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

              <div className="field full">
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

              <div className="field full">
                <label className="toggle-row">
                  <input
                    type="checkbox"
                    checked={autoBackup}
                    onChange={(e) => setAutoBackup(e.target.checked)}
                  />
                  <span>起動前に自動バックアップ</span>
                </label>
              </div>
            </div>
          ) : (
            <>
              <div className="eula-box">
                <div>
                  <a
                    href="https://aka.ms/MinecraftEULA"
                    target="_blank"
                    rel="noreferrer"
                  >
                    https://aka.ms/MinecraftEULA
                  </a>
                </div>
                <div>
                  {name} / {SERVER_TYPE_LABEL[serverType]} {mcVersion}
                  {isModLoader && loaderVersion ? ` (${loaderVersion})` : ""}
                  {!isBedrock
                    ? ` / ${memoryMb} MB / Java ${selectedVersionInfo?.requiredJava ?? 21}`
                    : ` / UDP ${port}`}
                </div>
              </div>

              <label className="toggle-row">
                <input
                  type="checkbox"
                  checked={eulaAccepted}
                  onChange={(e) => setEulaAccepted(e.target.checked)}
                />
                <span>Minecraft EULA に同意する</span>
              </label>
            </>
          )}
        </div>

        <div className="modal-footer">
          {step > 1 && !creating && (
            <button
              type="button"
              className="btn"
              onClick={() => setStep((s) => (s === 3 ? 2 : 1))}
            >
              戻る
            </button>
          )}

          <div className="modal-footer-right">
            <button
              type="button"
              className="btn"
              disabled={creating}
              onClick={onClose}
            >
              キャンセル
            </button>

            {step === 1 && (
              <button
                type="button"
                className="btn btn-primary"
                disabled={!canGoStep2}
                onClick={() => setStep(2)}
              >
                次へ
              </button>
            )}
            {step === 2 && (
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setStep(3)}
              >
                次へ
              </button>
            )}
            {step === 3 && (
              <button
                type="button"
                className="btn btn-primary"
                disabled={!eulaAccepted || creating}
                onClick={handleCreate}
              >
                {creating ? "作成中..." : "作成"}
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
