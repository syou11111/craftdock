import { useCallback, useEffect, useState } from "react";
import {
  Archive,
  Box,
  Copy,
  FolderOpen,
  PackageOpen,
  Play,
  Puzzle,
  RotateCw,
  Settings,
  Square,
  Terminal,
  Trash2,
  ZapOff,
} from "lucide-react";
import {
  api,
  onAppCloseRequested,
  onServerCrash,
  onServerLog,
  onServerStats,
} from "./api";
import { BackupTab } from "./components/BackupTab";
import { CloneInstanceModal } from "./components/CloneInstanceModal";
import { CloseConfirmModal } from "./components/CloseConfirmModal";
import { ConsoleTab } from "./components/ConsoleTab";
import { CreateInstanceModal } from "./components/CreateInstanceModal";
import { ImportModpackModal } from "./components/ImportModpackModal";
import { LibraryView } from "./components/LibraryView";
import { ModsTab } from "./components/ModsTab";
import { PortholePanel } from "./components/PortholePanel";
import { SettingsTab } from "./components/SettingsTab";
import { Sidebar } from "./components/Sidebar";
import {
  SERVER_TYPE_LABEL,
  type ArchivedInstance,
  type BackupItem,
  type CrashReportSummary,
  type InstanceConfig,
  type ModEntry,
  type RuntimeStats,
  type ServerLogEvent,
  type ServerProperties,
  type ServerStatus,
  type SystemMemoryInfo,
} from "./types";
import "./styles.css";

type TabKey = "console" | "mods" | "settings" | "backups";

const STATUS_TEXT: Record<ServerStatus, string> = {
  stopped: "停止中",
  starting: "起動中",
  running: "稼働中",
  stopping: "停止処理中",
};

const EMPTY_STATS: RuntimeStats = {
  runningInstanceId: null,
  status: "stopped",
  uptimeSecs: 0,
  cpuPercent: 0,
  memoryMb: 0,
  players: [],
};

function formatSize(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function App() {
  const [instances, setInstances] = useState<InstanceConfig[]>([]);
  const [archivedInstances, setArchivedInstances] = useState<ArchivedInstance[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedArchivedId, setSelectedArchivedId] = useState<string | null>(null);
  const [showingLibrary, setShowingLibrary] = useState(false);
  const [activeTab, setActiveTab] = useState<TabKey>("console");

  const [systemMemory, setSystemMemory] = useState<SystemMemoryInfo>({
    totalMb: 8192,
    recommendedMb: 2048,
  });

  const [stats, setStats] = useState<RuntimeStats>(EMPTY_STATS);
  const [logs, setLogs] = useState<ServerLogEvent[]>([]);
  const [crashReport, setCrashReport] = useState<CrashReportSummary | null>(null);
  const [properties, setProperties] = useState<ServerProperties | null>(null);
  const [backups, setBackups] = useState<BackupItem[]>([]);
  const [mods, setMods] = useState<ModEntry[]>([]);

  const [showCreateModal, setShowCreateModal] = useState(false);
  const [showImportModal, setShowImportModal] = useState(false);
  const [showCloneModal, setShowCloneModal] = useState(false);
  const [showCloseModal, setShowCloseModal] = useState(false);
  const [closeStopping, setCloseStopping] = useState(false);
  const [closeError, setCloseError] = useState<string | null>(null);

  const [actionBusy, setActionBusy] = useState(false);
  const [banner, setBanner] = useState<{
    type: "error" | "info" | "success";
    text: string;
  } | null>(null);

  const showNotice = useCallback(
    (type: "error" | "info" | "success", text: string) => {
      setBanner({ type, text });
    },
    []
  );

  const refreshInstances = useCallback(async (selectId?: string) => {
    const [list, archList] = await Promise.all([
      api.listInstances(),
      api.listArchivedInstances(),
    ]);
    setInstances(list);
    setArchivedInstances(archList);
    setSelectedId((prev) => {
      if (selectId) return selectId;
      if (prev && list.some((i) => i.id === prev)) return prev;
      return list.length > 0 ? list[0].id : null;
    });
  }, []);

  useEffect(() => {
    (async () => {
      try {
        const [mem, currentStats] = await Promise.all([
          api.getSystemMemory(),
          api.getRuntimeStats(),
        ]);
        setSystemMemory(mem);
        setStats(currentStats);
        await refreshInstances();
      } catch (e) {
        showNotice("error", String(e));
      }
    })();
  }, [refreshInstances, showNotice]);

  useEffect(() => {
    if (!selectedId || selectedArchivedId) {
      setProperties(null);
      setBackups([]);
      setLogs([]);
      setMods([]);
      return;
    }
    let active = true;
    (async () => {
      try {
        const [props, bks, instLogs, instMods] = await Promise.all([
          api.getServerProperties(selectedId),
          api.listBackups(selectedId),
          api.getServerLogs(selectedId),
          api.listMods(selectedId),
        ]);
        if (!active) return;
        setProperties(props);
        setBackups(bks);
        setLogs(instLogs);
        setMods(instMods);
      } catch (e) {
        if (!active) return;
        showNotice("error", String(e));
      }
    })();
    return () => {
      active = false;
    };
  }, [selectedId, selectedArchivedId, showNotice]);

  useEffect(() => {
    let unLog: (() => void) | undefined;
    let unStats: (() => void) | undefined;
    let unCrash: (() => void) | undefined;
    let unClose: (() => void) | undefined;

    onServerStats((nextStats) => setStats(nextStats)).then((fn) => {
      unStats = fn;
    });

    onServerLog((entry) => {
      setLogs((prev) => {
        if (entry.instanceId !== selectedId) return prev;
        const next = [...prev, entry];
        return next.length > 1000 ? next.slice(next.length - 1000) : next;
      });
    }).then((fn) => {
      unLog = fn;
    });

    onServerCrash((report) => {
      if (report.instanceId === selectedId) {
        setCrashReport(report);
      }
    }).then((fn) => {
      unCrash = fn;
    });

    onAppCloseRequested(() => {
      setCloseError(null);
      setCloseStopping(false);
      setShowCloseModal(true);
    }).then((fn) => {
      unClose = fn;
    });

    return () => {
      unLog?.();
      unStats?.();
      unCrash?.();
      unClose?.();
    };
  }, [selectedId]);

  const selectedInstance =
    !selectedArchivedId && !showingLibrary
      ? instances.find((i) => i.id === selectedId) ?? null
      : null;
  const selectedArchived =
    selectedArchivedId && !showingLibrary
      ? archivedInstances.find((a) => a.id === selectedArchivedId) ?? null
      : null;

  const isAnyRunning = stats.status !== "stopped";
  const isThisRunning =
    selectedInstance !== null &&
    stats.runningInstanceId === selectedInstance.id &&
    stats.status !== "stopped";
  const isOtherRunning =
    selectedInstance !== null && isAnyRunning && !isThisRunning;
  const otherRunningInstance = isOtherRunning
    ? instances.find((i) => i.id === stats.runningInstanceId) ?? null
    : null;

  const modsTabLabel =
    selectedInstance?.serverType === "paper"
      ? "プラグイン"
      : selectedInstance?.serverType === "bedrock"
      ? "アドオン"
      : "Mod";

  const handleStart = async () => {
    if (!selectedInstance) return;
    setBanner(null);
    setCrashReport(null);
    setActionBusy(true);
    try {
      await api.startServer(selectedInstance.id);
      const bks = await api.listBackups(selectedInstance.id);
      setBackups(bks);
      setActiveTab("console");
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleFixClientOnlyAndRestart = async () => {
    if (!selectedInstance || !crashReport?.offendingModFile) return;
    const targetFile = crashReport.offendingModFile.toLowerCase();
    const matched = mods.find((m) => m.filename.toLowerCase() === targetFile);
    if (!matched) {
      showNotice("error", `${crashReport.offendingModFile} が Mod 一覧に見つかりません`);
      return;
    }
    setActionBusy(true);
    try {
      const nextMods = await api.updateModSides(
        selectedInstance.id,
        matched.id,
        "unsupported",
        "required"
      );
      setMods(nextMods);
      setCrashReport(null);
      await api.startServer(selectedInstance.id);
      showNotice("success", `${matched.filename} を「クライアントのみ」に変更して再起動しました`);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleStop = async () => {
    setBanner(null);
    setActionBusy(true);
    try {
      await api.stopServer();
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleRestart = async () => {
    if (!selectedInstance) return;
    setBanner(null);
    setActionBusy(true);
    try {
      await api.restartServer(selectedInstance.id);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleForceKill = async () => {
    const ok = window.confirm("強制終了しますか？");
    if (!ok) return;
    setActionBusy(true);
    try {
      await api.forceKillServer();
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleSendCommand = async (cmd: string) => {
    try {
      await api.sendServerCommand(cmd);
    } catch (e) {
      showNotice("error", String(e));
    }
  };

  const handleSaveInstance = async (req: {
    id: string;
    name: string;
    port: number;
    memoryMb: number;
    autoBackup: boolean;
    discordWebhookUrl: string | null;
  }) => {
    try {
      const updated = await api.updateInstanceConfig(req);
      setInstances((prev) =>
        prev.map((i) => (i.id === updated.id ? updated : i))
      );
    } catch (e) {
      showNotice("error", String(e));
      throw e;
    }
  };

  const handleSaveProperties = async (props: ServerProperties) => {
    if (!selectedInstance) return;
    try {
      await api.saveServerProperties(selectedInstance.id, props);
      setProperties(props);
      showNotice("success", "保存しました");
    } catch (e) {
      showNotice("error", String(e));
      throw e;
    }
  };

  const handleCreateBackup = async () => {
    if (!selectedInstance) return;
    setActionBusy(true);
    try {
      await api.createBackup(selectedInstance.id);
      const bks = await api.listBackups(selectedInstance.id);
      setBackups(bks);
      showNotice("success", "バックアップ完了");
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleRestoreBackup = async (filename: string) => {
    if (!selectedInstance) return;
    const ok = window.confirm(`${filename} を復元しますか？`);
    if (!ok) return;
    setActionBusy(true);
    try {
      await api.restoreBackup(selectedInstance.id, filename);
      const props = await api.getServerProperties(selectedInstance.id);
      setProperties(props);
      showNotice("success", "復元完了");
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleDeleteBackup = async (filename: string) => {
    if (!selectedInstance) return;
    const ok = window.confirm(`${filename} を削除しますか？`);
    if (!ok) return;
    setActionBusy(true);
    try {
      await api.deleteBackup(selectedInstance.id, filename);
      const bks = await api.listBackups(selectedInstance.id);
      setBackups(bks);
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleArchiveInstance = async () => {
    if (!selectedInstance) return;
    const ok = window.confirm(`「${selectedInstance.name}」を圧縮しますか？`);
    if (!ok) return;
    setActionBusy(true);
    try {
      const arch = await api.archiveInstance(selectedInstance.id);
      await refreshInstances();
      setSelectedArchivedId(arch.id);
      showNotice("success", "圧縮しました");
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleRestoreArchived = async () => {
    if (!selectedArchived) return;
    setActionBusy(true);
    try {
      const restored = await api.restoreArchivedInstance(selectedArchived.id);
      setSelectedArchivedId(null);
      await refreshInstances(restored.id);
      setActiveTab("console");
      showNotice("success", "復元しました");
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleDeleteArchived = async () => {
    if (!selectedArchived) return;
    const ok = window.confirm(`「${selectedArchived.name}」を削除しますか？`);
    if (!ok) return;
    setActionBusy(true);
    try {
      await api.deleteArchivedInstance(selectedArchived.id);
      setSelectedArchivedId(null);
      await refreshInstances();
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleDeleteInstance = async () => {
    if (!selectedInstance) return;
    const ok = window.confirm(`「${selectedInstance.name}」を削除しますか？`);
    if (!ok) return;
    setActionBusy(true);
    try {
      await api.deleteInstance(selectedInstance.id);
      await refreshInstances();
    } catch (e) {
      showNotice("error", String(e));
    } finally {
      setActionBusy(false);
    }
  };

  const handleStopAndExit = async () => {
    setCloseStopping(true);
    setCloseError(null);
    try {
      await api.confirmAppExit(true, false);
    } catch (e) {
      setCloseError(String(e));
      setCloseStopping(false);
    }
  };

  const handleForceExit = async () => {
    setCloseStopping(true);
    await api.confirmAppExit(false, true);
  };

  return (
    <div className="app-shell">
      <Sidebar
        instances={instances}
        archivedInstances={archivedInstances}
        selectedId={selectedId}
        selectedArchivedId={selectedArchivedId}
        showingLibrary={showingLibrary}
        runningInstanceId={stats.runningInstanceId}
        serverStatus={stats.status}
        onSelect={(id) => {
          setShowingLibrary(false);
          setSelectedArchivedId(null);
          setSelectedId(id);
          setCrashReport(null);
          setBanner(null);
        }}
        onSelectArchived={(id) => {
          setShowingLibrary(false);
          setSelectedArchivedId(id);
          setCrashReport(null);
          setBanner(null);
        }}
        onOpenLibrary={() => {
          setShowingLibrary(true);
          setBanner(null);
        }}
        onOpenCreate={() => setShowCreateModal(true)}
        onOpenImportModpack={() => setShowImportModal(true)}
      />

      <main className="main-area">
        {banner && (
          <div className={`banner banner-${banner.type}`}>
            <span>{banner.text}</span>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setBanner(null)}
            >
              閉じる
            </button>
          </div>
        )}

        {showingLibrary ? (
          <LibraryView onNotify={showNotice} />
        ) : selectedArchived ? (
          <div className="card" style={{ maxWidth: 520, display: "flex", flexDirection: "column", gap: 14 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <Archive size={20} color="var(--text-secondary)" />
              <h2 style={{ margin: 0 }}>{selectedArchived.name}</h2>
              <span className="badge">アーカイブ済</span>
            </div>
            <div className="server-sub-meta">
              <span>{SERVER_TYPE_LABEL[selectedArchived.serverType]}</span>
              <span>{selectedArchived.mcVersion}</span>
              <span>{formatSize(selectedArchived.sizeBytes)}</span>
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="btn btn-primary"
                disabled={actionBusy}
                onClick={handleRestoreArchived}
              >
                <PackageOpen size={15} />
                復元
              </button>
              <button
                type="button"
                className="btn btn-danger"
                disabled={actionBusy}
                onClick={handleDeleteArchived}
              >
                <Trash2 size={15} />
                削除
              </button>
            </div>
          </div>
        ) : !selectedInstance ? (
          <div className="empty-state">
            <div className="empty-state-icon">
              <Box size={30} />
            </div>
            <h2>CraftDock</h2>
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => setShowCreateModal(true)}
            >
              新規サーバー作成
            </button>
          </div>
        ) : (
          <>
            <header className="server-header">
              <div className="server-title-group">
                <div className="server-title-row">
                  <h1 className="server-title">{selectedInstance.name}</h1>
                  <span
                    className={`badge status-${
                      isThisRunning ? stats.status : "stopped"
                    }`}
                  >
                    <span
                      className={`status-dot ${
                        isThisRunning ? stats.status : "stopped"
                      }`}
                    />
                    {isThisRunning ? STATUS_TEXT[stats.status] : "停止中"}
                  </span>
                </div>
                <div className="server-sub-meta">
                  <span>{SERVER_TYPE_LABEL[selectedInstance.serverType]}</span>
                  <span>{selectedInstance.mcVersion}</span>
                  {selectedInstance.serverType !== "bedrock" && (
                    <>
                      <span>Java {selectedInstance.javaMajor}</span>
                      <span>{selectedInstance.memoryMb} MB</span>
                    </>
                  )}
                </div>
              </div>

              <div className="header-actions">
                {!isThisRunning ? (
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={actionBusy || isOtherRunning}
                    onClick={handleStart}
                  >
                    <Play size={15} />
                    起動
                  </button>
                ) : (
                  <>
                    <button
                      type="button"
                      className="btn"
                      disabled={actionBusy || stats.status === "stopping"}
                      onClick={handleRestart}
                    >
                      <RotateCw size={15} />
                      再起動
                    </button>
                    <button
                      type="button"
                      className="btn btn-danger"
                      disabled={actionBusy || stats.status === "stopping"}
                      onClick={handleStop}
                    >
                      <Square size={15} />
                      停止
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={actionBusy}
                      onClick={handleForceKill}
                    >
                      <ZapOff size={14} />
                      強制終了
                    </button>
                  </>
                )}

                <button
                  type="button"
                  className="btn"
                  disabled={actionBusy}
                  onClick={() => setShowCloneModal(true)}
                  title="複製"
                >
                  <Copy size={15} />
                </button>
                <button
                  type="button"
                  className="btn"
                  disabled={actionBusy || isThisRunning}
                  onClick={handleArchiveInstance}
                  title="圧縮"
                >
                  <Archive size={15} />
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => api.openInstanceFolder(selectedInstance.id)}
                  title="フォルダを開く"
                >
                  <FolderOpen size={15} />
                </button>
                <button
                  type="button"
                  className="btn btn-danger"
                  disabled={actionBusy || isThisRunning}
                  onClick={handleDeleteInstance}
                  title="削除"
                >
                  <Trash2 size={15} />
                </button>
              </div>
            </header>

            {isOtherRunning && (
              <div className="banner banner-info">
                <span>
                  「<strong>{otherRunningInstance?.name ?? "別のサーバー"}</strong>」が稼働中です。
                </span>
                {otherRunningInstance && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => setSelectedId(otherRunningInstance.id)}
                  >
                    切り替え
                  </button>
                )}
              </div>
            )}

            {crashReport && crashReport.instanceId === selectedInstance.id && (
              <div
                className="banner banner-error"
                style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", gap: 10, alignItems: "center" }}>
                  <strong>{crashReport.title}</strong>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => setCrashReport(null)}
                  >
                    閉じる
                  </button>
                </div>
                <div style={{ fontSize: 13 }}>{crashReport.detail}</div>
                <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center" }}>
                  {crashReport.isClientOnlyError && crashReport.offendingModFile && (
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={actionBusy}
                      onClick={handleFixClientOnlyAndRestart}
                    >
                      「クライアントのみ」にして再起動
                    </button>
                  )}
                  {crashReport.crashFile && (
                    <span style={{ fontSize: 11.5, fontFamily: "var(--font-mono)", opacity: 0.85 }}>
                      {crashReport.crashFile}
                    </span>
                  )}
                </div>
              </div>
            )}

            <PortholePanel instance={selectedInstance} />

            <nav className="tabs">
              <button
                type="button"
                className={`tab-btn ${activeTab === "console" ? "active" : ""}`}
                onClick={() => setActiveTab("console")}
              >
                <Terminal size={15} />
                コンソール
              </button>
              <button
                type="button"
                className={`tab-btn ${activeTab === "mods" ? "active" : ""}`}
                onClick={() => setActiveTab("mods")}
              >
                <Puzzle size={15} />
                {selectedInstance.serverType === "bedrock"
                  ? modsTabLabel
                  : `${modsTabLabel} (${mods.length})`}
              </button>
              <button
                type="button"
                className={`tab-btn ${activeTab === "settings" ? "active" : ""}`}
                onClick={() => setActiveTab("settings")}
              >
                <Settings size={15} />
                設定
              </button>
              <button
                type="button"
                className={`tab-btn ${activeTab === "backups" ? "active" : ""}`}
                onClick={() => setActiveTab("backups")}
              >
                <Archive size={15} />
                バックアップ ({backups.length})
              </button>
            </nav>

            {activeTab === "console" && (
              <ConsoleTab
                isThisRunning={isThisRunning}
                status={stats.status}
                stats={stats}
                allocatedMemoryMb={selectedInstance.memoryMb}
                logs={logs}
                onSendCommand={handleSendCommand}
              />
            )}

            {activeTab === "mods" && (
              <ModsTab
                instance={selectedInstance}
                mods={mods}
                onModsChanged={setMods}
                onGeyserInstalled={() => {
                  refreshInstances(selectedInstance.id);
                }}
                onNotify={showNotice}
              />
            )}

            {activeTab === "settings" && (
              <SettingsTab
                instance={selectedInstance}
                allInstances={instances}
                properties={properties}
                systemMemory={systemMemory}
                isThisRunning={isThisRunning}
                onSaveInstance={handleSaveInstance}
                onSaveProperties={handleSaveProperties}
                onNotify={showNotice}
              />
            )}

            {activeTab === "backups" && (
              <BackupTab
                backups={backups}
                isThisRunning={isThisRunning}
                busy={actionBusy}
                onCreateBackup={handleCreateBackup}
                onRestoreBackup={handleRestoreBackup}
                onDeleteBackup={handleDeleteBackup}
              />
            )}
          </>
        )}
      </main>

      {showCreateModal && (
        <CreateInstanceModal
          systemMemory={systemMemory}
          onClose={() => setShowCreateModal(false)}
          onCreated={async (created) => {
            setShowCreateModal(false);
            setShowingLibrary(false);
            setSelectedArchivedId(null);
            await refreshInstances(created.id);
            setActiveTab("console");
            showNotice("success", `「${created.name}」を作成しました`);
          }}
        />
      )}

      {showImportModal && (
        <ImportModpackModal
          systemMemory={systemMemory}
          onClose={() => setShowImportModal(false)}
          onImported={async (res) => {
            setShowImportModal(false);
            setShowingLibrary(false);
            setSelectedArchivedId(null);
            await refreshInstances(res.instance.id);
            setActiveTab("mods");
            showNotice(
              "success",
              `「${res.instance.name}」を読み込みました (${res.installedMods} 件)`
            );
          }}
        />
      )}

      {showCloneModal && selectedInstance && (
        <CloneInstanceModal
          source={selectedInstance}
          onClose={() => setShowCloneModal(false)}
          onCloned={async (created) => {
            setShowCloneModal(false);
            setShowingLibrary(false);
            setSelectedArchivedId(null);
            await refreshInstances(created.id);
            setActiveTab("console");
            showNotice("success", `「${created.name}」を複製しました`);
          }}
        />
      )}

      {showCloseModal && (
        <CloseConfirmModal
          stopping={closeStopping}
          error={closeError}
          onStopAndExit={handleStopAndExit}
          onForceExit={handleForceExit}
          onCancel={() => {
            setShowCloseModal(false);
            setCloseError(null);
          }}
        />
      )}
    </div>
  );
}

export default App;
