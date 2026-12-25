import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Download, KeyRound, Library, Package, Puzzle, Search, Trash2, Upload } from "lucide-react";
import { api } from "../api";
import { BedrockAddonsPanel } from "./BedrockAddonsPanel";
import {
  SERVER_TYPE_LABEL,
  type InstanceConfig,
  type LibraryModItem,
  type ModEntry,
  type ModSearchHit,
  type ModSide,
  type ModVersionOption,
} from "../types";

interface ModsTabProps {
  instance: InstanceConfig;
  mods: ModEntry[];
  onModsChanged: (mods: ModEntry[]) => void;
  onGeyserInstalled?: () => void;
  onNotify: (type: "error" | "info" | "success", text: string) => void;
}

type SubView = "installed" | "library" | "modrinth" | "curseforge";

function sideModeLabel(serverSide: ModSide, clientSide: ModSide): string {
  const s = serverSide !== "unsupported";
  const c = clientSide !== "unsupported";
  if (serverSide === "unknown" && clientSide === "unknown") return "CurseForge";
  if (s && c) return "両方";
  if (s) return "サーバーのみ";
  if (c) return "クライアントのみ";
  return "未設定";
}

function nextSidePreset(
  serverSide: ModSide,
  clientSide: ModSide
): { serverSide: ModSide; clientSide: ModSide } {
  const s = serverSide !== "unsupported";
  const c = clientSide !== "unsupported";
  if (s && c) {
    return { serverSide: "required", clientSide: "unsupported" };
  }
  if (s && !c) {
    return { serverSide: "unsupported", clientSide: "required" };
  }
  return { serverSide: "required", clientSide: "required" };
}

function formatDownloads(count: number): string {
  if (count >= 1_000_000) return `${(count / 1_000_000).toFixed(1)}M`;
  if (count >= 1_000) return `${Math.round(count / 1_000)}K`;
  return String(count);
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunk = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export function ModsTab({
  instance,
  mods,
  onModsChanged,
  onGeyserInstalled,
  onNotify,
}: ModsTabProps) {
  const isPaper = instance.serverType === "paper";
  const isVanilla = instance.serverType === "vanilla";
  const isBedrock = instance.serverType === "bedrock";
  const label = isPaper ? "プラグイン" : "Mod";
  const [installingGeyser, setInstallingGeyser] = useState(false);

  const [subView, setSubView] = useState<SubView>("installed");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [exporting, setExporting] = useState(false);
  const [dragging, setDragging] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  // Modrinth 検索
  const [mrQuery, setMrQuery] = useState("");
  const [mrSearching, setMrSearching] = useState(false);
  const [mrResults, setMrResults] = useState<ModSearchHit[]>([]);
  const [mrLoaded, setMrLoaded] = useState(false);

  // CurseForge API キー & 検索
  const [cfApiKeyInput, setCfApiKeyInput] = useState("");
  const [cfHasKey, setCfHasKey] = useState(false);
  const [cfEditingKey, setCfEditingKey] = useState(false);
  const [cfQuery, setCfQuery] = useState("");
  const [cfSearching, setCfSearching] = useState(false);
  const [cfResults, setCfResults] = useState<ModSearchHit[]>([]);
  const [cfLoaded, setCfLoaded] = useState(false);

  // バージョン選択パネル
  const [expandedVersionKey, setExpandedVersionKey] = useState<string | null>(null);
  const [versionOptions, setVersionOptions] = useState<ModVersionOption[]>([]);
  const [versionLoading, setVersionLoading] = useState(false);

  // 共有ライブラリから取得
  const [libMods, setLibMods] = useState<LibraryModItem[]>([]);
  const [libSelectedIds, setLibSelectedIds] = useState<Set<string>>(new Set());
  const [libLoading, setLibLoading] = useState(false);
  const [libApplying, setLibApplying] = useState(false);

  const sortedLibMods = useMemo(() => {
    return [...libMods].sort((a, b) => {
      const aMatch =
        a.serverType === instance.serverType && a.mcVersion === instance.mcVersion ? 0 : 1;
      const bMatch =
        b.serverType === instance.serverType && b.mcVersion === instance.mcVersion ? 0 : 1;
      if (aMatch !== bMatch) return aMatch - bMatch;
      return a.title.toLowerCase().localeCompare(b.title.toLowerCase());
    });
  }, [libMods, instance.serverType, instance.mcVersion]);

  useEffect(() => {
    if (subView !== "library") return;
    let active = true;
    setLibLoading(true);
    api
      .getLibraryOverview()
      .then((ov) => {
        if (!active) return;
        setLibMods(ov.mods);
        setLibSelectedIds(new Set());
      })
      .catch((err) => {
        if (!active) return;
        onNotify("error", String(err));
      })
      .finally(() => {
        if (active) setLibLoading(false);
      });
    return () => {
      active = false;
    };
  }, [subView, onNotify]);

  useEffect(() => {
    api.getAppConfig().then((cfg) => {
      const has = Boolean(cfg.curseforgeApiKey && cfg.curseforgeApiKey.trim());
      setCfHasKey(has);
      setCfApiKeyInput(cfg.curseforgeApiKey ?? "");
    });
  }, []);

  const runModrinthSearch = useCallback(
    async (q: string) => {
      setMrSearching(true);
      try {
        const hits = await api.searchMods(instance.id, q);
        setMrResults(hits);
      } catch (err) {
        onNotify("error", String(err));
      } finally {
        setMrSearching(false);
        setMrLoaded(true);
      }
    },
    [instance.id, onNotify]
  );

  const runCurseforgeSearch = useCallback(
    async (q: string) => {
      setCfSearching(true);
      try {
        const hits = await api.searchCurseforgeMods(instance.id, q);
        setCfResults(hits);
      } catch (err) {
        onNotify("error", String(err));
      } finally {
        setCfSearching(false);
        setCfLoaded(true);
      }
    },
    [instance.id, onNotify]
  );

  useEffect(() => {
    setMrResults([]);
    setMrQuery("");
    setMrLoaded(false);
    setCfResults([]);
    setCfQuery("");
    setCfLoaded(false);
    setExpandedVersionKey(null);
    setVersionOptions([]);
  }, [instance.id]);

  useEffect(() => {
    if (!isVanilla && !isBedrock && subView === "modrinth" && !mrLoaded) {
      runModrinthSearch("");
    }
  }, [isVanilla, isBedrock, subView, mrLoaded, runModrinthSearch]);

  useEffect(() => {
    if (!isVanilla && !isBedrock && subView === "curseforge" && cfHasKey && !cfEditingKey && !cfLoaded) {
      runCurseforgeSearch("");
    }
  }, [isVanilla, isBedrock, subView, cfHasKey, cfEditingKey, cfLoaded, runCurseforgeSearch]);

  if (isBedrock) {
    return (
      <BedrockAddonsPanel instanceId={instance.id} onNotify={onNotify} />
    );
  }

  if (isVanilla) {
    return (
      <div className="card" style={{ color: "var(--text-secondary)" }}>
        Vanilla は Mod / プラグイン非対応です。
      </div>
    );
  }

  const handleInstallGeyser = async () => {
    setInstallingGeyser(true);
    try {
      const next = await api.installGeyserAndFloodgate(instance.id);
      onModsChanged(next);
      onGeyserInstalled?.();
      onNotify("success", "Geyser + Floodgate を導入しました");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setInstallingGeyser(false);
    }
  };

  const handleSaveCfKey = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = cfApiKeyInput.trim();
    try {
      const current = await api.getAppConfig();
      await api.saveAppConfig({
        ...current,
        curseforgeApiKey: trimmed || null,
      });
      const has = trimmed.length > 0;
      setCfHasKey(has);
      setCfEditingKey(false);
      setCfLoaded(false);
      onNotify("success", has ? "API キーを保存しました" : "API キーを削除しました");
    } catch (err) {
      onNotify("error", String(err));
    }
  };

  const handleInstallModrinth = async (projectId: string) => {
    setBusyId(projectId);
    try {
      const next = await api.installModrinthMod(instance.id, projectId);
      onModsChanged(next);
      onNotify("success", "追加しました");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleInstallCurseforge = async (modId: string) => {
    setBusyId(`cf:${modId}`);
    try {
      const next = await api.installCurseforgeMod(instance.id, modId);
      onModsChanged(next);
      onNotify("success", "追加しました");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleToggleVersions = async (
    source: "modrinth" | "curseforge",
    projectId: string
  ) => {
    const key = source === "curseforge" ? `cf:${projectId}` : projectId;
    if (expandedVersionKey === key) {
      setExpandedVersionKey(null);
      return;
    }
    setExpandedVersionKey(key);
    setVersionOptions([]);
    setVersionLoading(true);
    try {
      const opts =
        source === "curseforge"
          ? await api.listCurseforgeVersions(instance.id, projectId)
          : await api.listModrinthVersions(instance.id, projectId);
      setVersionOptions(opts);
    } catch (err) {
      onNotify("error", String(err));
      setExpandedVersionKey(null);
    } finally {
      setVersionLoading(false);
    }
  };

  const handleInstallSpecificVersion = async (
    source: "modrinth" | "curseforge",
    projectId: string,
    versionId: string
  ) => {
    const key = source === "curseforge" ? `cf:${projectId}` : projectId;
    setBusyId(`${key}:${versionId}`);
    try {
      const next =
        source === "curseforge"
          ? await api.installCurseforgeModVersion(
              instance.id,
              projectId,
              Number(versionId)
            )
          : await api.installModrinthModVersion(
              instance.id,
              projectId,
              versionId
            );
      onModsChanged(next);
      setExpandedVersionKey(null);
      onNotify("success", "追加しました");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleToggle = async (mod: ModEntry) => {
    setBusyId(mod.id);
    try {
      const next = await api.toggleMod(instance.id, mod.id, !mod.enabled);
      onModsChanged(next);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleCycleSide = async (mod: ModEntry) => {
    setBusyId(mod.id);
    try {
      const preset = nextSidePreset(mod.serverSide, mod.clientSide);
      const next = await api.updateModSides(
        instance.id,
        mod.id,
        preset.serverSide,
        preset.clientSide
      );
      onModsChanged(next);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleRemove = async (mod: ModEntry) => {
    setBusyId(mod.id);
    try {
      const next = await api.removeMod(instance.id, mod.id);
      onModsChanged(next);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleExport = async () => {
    setExporting(true);
    try {
      const res = await api.exportClientModPack(instance.id);
      onNotify("success", `共有パック出力完了 (${res.modCount} 件)`);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setExporting(false);
    }
  };

  const importFiles = async (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    const files = Array.from(fileList).filter((f) =>
      f.name.toLowerCase().endsWith(".jar")
    );
    if (files.length === 0) {
      onNotify("error", ".jar ファイルを選択してください");
      return;
    }

    setBusyId("upload");
    try {
      let current = mods;
      for (const file of files) {
        const buf = await file.arrayBuffer();
        const b64 = arrayBufferToBase64(buf);
        current = await api.addLocalMod(
          instance.id,
          file.name,
          b64,
          "required",
          isPaper ? "unsupported" : "required"
        );
      }
      onModsChanged(current);
      onNotify("success", `${files.length} 件追加しました`);
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleApplyFromLibrary = async () => {
    if (libSelectedIds.size === 0) return;
    setLibApplying(true);
    try {
      const next = await api.applyLibraryModsToInstance(
        instance.id,
        Array.from(libSelectedIds)
      );
      onModsChanged(next);
      onNotify("success", `${libSelectedIds.size} 件追加しました`);
      setSubView("installed");
    } catch (err) {
      onNotify("error", String(err));
    } finally {
      setLibApplying(false);
    }
  };

  const renderSearchResults = (
    results: ModSearchHit[],
    searching: boolean,
    source: "modrinth" | "curseforge"
  ) => {
    if (searching && results.length === 0) {
      return (
        <div style={{ padding: "32px 0", textAlign: "center", color: "var(--text-muted)" }}>
          読み込み中...
        </div>
      );
    }
    if (results.length === 0) {
      return (
        <div style={{ padding: "32px 0", textAlign: "center", color: "var(--text-muted)" }}>
          見つかりませんでした
        </div>
      );
    }
    return (
      <div className="mod-search-results">
        {results.map((hit) => {
          const projectKey = source === "curseforge" ? `cf:${hit.projectId}` : hit.projectId;
          const installed = mods.some((m) => m.projectId === projectKey);
          const isBusy = busyId === projectKey;
          const isExpanded = expandedVersionKey === projectKey;
          return (
            <div key={projectKey} style={{ display: "flex", flexDirection: "column", gap: 6 }}>
              <div className="mod-hit">
                <div className="mod-icon">
                  {hit.iconUrl ? (
                    <img src={hit.iconUrl} alt="" />
                  ) : (
                    <Puzzle size={20} color="var(--text-muted)" />
                  )}
                </div>

                <div className="mod-hit-info">
                  <div className="mod-hit-title">
                    <span>{hit.title}</span>
                    {source === "modrinth" && (
                      <span className="badge">
                        {sideModeLabel(hit.serverSide, hit.clientSide)}
                      </span>
                    )}
                    <span className="mod-downloads">
                      <Download size={12} />
                      {formatDownloads(hit.downloads)}
                    </span>
                  </div>
                  <div className="mod-hit-desc">{hit.description}</div>
                </div>

                <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                  <button
                    type="button"
                    className={`btn btn-sm ${isExpanded ? "btn-primary" : ""}`}
                    onClick={() => handleToggleVersions(source, hit.projectId)}
                  >
                    バージョン
                  </button>
                  <button
                    type="button"
                    className={`btn btn-sm ${installed ? "" : "btn-primary"}`}
                    disabled={installed || isBusy}
                    onClick={() =>
                      source === "curseforge"
                        ? handleInstallCurseforge(hit.projectId)
                        : handleInstallModrinth(hit.projectId)
                    }
                    style={{ minWidth: 82 }}
                  >
                    <Download size={13} />
                    {installed ? "導入済" : isBusy ? "追加中..." : "追加"}
                  </button>
                </div>
              </div>

              {isExpanded && (
                <div
                  className="eula-box"
                  style={{ maxHeight: 220, overflowY: "auto", gap: 6, marginLeft: 16 }}
                >
                  {versionLoading ? (
                    <div style={{ fontSize: 12, color: "var(--text-muted)" }}>
                      取得中...
                    </div>
                  ) : versionOptions.length === 0 ? (
                    <div style={{ fontSize: 12, color: "var(--text-muted)" }}>
                      対応バージョンなし
                    </div>
                  ) : (
                    versionOptions.map((ver) => {
                      const verBusy = busyId === `${projectKey}:${ver.versionId}`;
                      return (
                        <div
                          key={ver.versionId}
                          style={{
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "space-between",
                            gap: 10,
                            fontSize: 12.5,
                          }}
                        >
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <span style={{ fontWeight: 600, color: "var(--text-primary)" }}>
                              {ver.versionNumber}
                            </span>{" "}
                            <span className="badge" style={{ fontSize: 10.5 }}>
                              {ver.releaseType}
                            </span>
                            <div
                              style={{
                                fontSize: 11,
                                color: "var(--text-muted)",
                                fontFamily: "var(--font-mono)",
                                overflow: "hidden",
                                textOverflow: "ellipsis",
                                whiteSpace: "nowrap",
                              }}
                            >
                              {ver.filename}
                            </div>
                          </div>
                          <button
                            type="button"
                            className="btn btn-sm btn-primary"
                            disabled={verBusy}
                            onClick={() =>
                              handleInstallSpecificVersion(
                                source,
                                hit.projectId,
                                ver.versionId
                              )
                            }
                            style={{ flexShrink: 0 }}
                          >
                            {verBusy ? "導入中..." : "導入"}
                          </button>
                        </div>
                      );
                    })
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
    );
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>
      <div className="subtab-bar">
        <div className="subtab-group">
          <button
            type="button"
            className={`subtab-btn ${subView === "installed" ? "active" : ""}`}
            onClick={() => setSubView("installed")}
          >
            導入済み ({mods.length})
          </button>
          <button
            type="button"
            className={`subtab-btn ${subView === "library" ? "active" : ""}`}
            onClick={() => setSubView("library")}
          >
            <Library size={14} />
            ライブラリ
          </button>
          <button
            type="button"
            className={`subtab-btn ${subView === "modrinth" ? "active" : ""}`}
            onClick={() => setSubView("modrinth")}
          >
            <Search size={14} />
            Modrinth
          </button>
          <button
            type="button"
            className={`subtab-btn ${subView === "curseforge" ? "active" : ""}`}
            onClick={() => setSubView("curseforge")}
          >
            <Search size={14} />
            CurseForge
          </button>
        </div>

        {isPaper ? (
          <button
            type="button"
            className={`btn btn-sm ${instance.geyserEnabled ? "" : "btn-primary"}`}
            disabled={installingGeyser || instance.geyserEnabled}
            onClick={handleInstallGeyser}
          >
            <Download size={14} />
            {instance.geyserEnabled
              ? "Geyser 導入済"
              : installingGeyser
              ? "導入中..."
              : "Geyser + Floodgate 導入"}
          </button>
        ) : (
          <button
            type="button"
            className="btn btn-primary btn-sm"
            disabled={exporting || mods.length === 0}
            onClick={handleExport}
          >
            <Package size={14} />
            {exporting ? "出力中..." : "クライアント共有パック出力"}
          </button>
        )}
      </div>

      {subView === "installed" ? (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div
            className={`dropzone ${dragging ? "dragging" : ""}`}
            onDragOver={(e) => {
              e.preventDefault();
              setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragging(false);
              importFiles(e.dataTransfer.files);
            }}
          >
            <Upload size={15} />
            <span>.jar をドロップ</span>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busyId === "upload"}
              onClick={() => fileInputRef.current?.click()}
            >
              ファイル選択
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept=".jar"
              multiple
              hidden
              onChange={(e) => {
                importFiles(e.target.files);
                e.target.value = "";
              }}
            />
          </div>

          {mods.length === 0 ? (
            <div
              style={{
                padding: "36px 12px",
                color: "var(--text-muted)",
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                gap: 12,
                fontSize: 13.5,
              }}
            >
              <span>{label}なし</span>
              <div style={{ display: "flex", gap: 8 }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => setSubView("modrinth")}
                >
                  <Search size={15} />
                  Modrinth
                </button>
                <button
                  type="button"
                  className="btn"
                  onClick={() => setSubView("curseforge")}
                >
                  <Search size={15} />
                  CurseForge
                </button>
              </div>
            </div>
          ) : (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th style={{ width: 64 }}>有効</th>
                    <th>名前</th>
                    <th>区分</th>
                    <th style={{ textAlign: "right" }}>操作</th>
                  </tr>
                </thead>
                <tbody>
                  {mods.map((m) => (
                    <tr key={m.id}>
                      <td>
                        <input
                          type="checkbox"
                          checked={m.enabled}
                          disabled={busyId === m.id}
                          onChange={() => handleToggle(m)}
                          style={{ accentColor: "var(--accent)", width: 16, height: 16 }}
                        />
                      </td>
                      <td>
                        <div style={{ fontWeight: 600 }}>{m.title}</div>
                        <div
                          style={{
                            fontSize: 11.5,
                            color: "var(--text-muted)",
                            fontFamily: "var(--font-mono)",
                          }}
                        >
                          {m.filename}
                        </div>
                      </td>
                      <td>
                        <button
                          type="button"
                          className="side-pill"
                          disabled={busyId === m.id}
                          onClick={() => handleCycleSide(m)}
                        >
                          {sideModeLabel(m.serverSide, m.clientSide)}
                        </button>
                      </td>
                      <td>
                        <div className="table-actions">
                          <button
                            type="button"
                            className="btn btn-sm btn-danger"
                            disabled={busyId === m.id}
                            onClick={() => handleRemove(m)}
                          >
                            <Trash2 size={13} />
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      ) : subView === "modrinth" ? (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <form
            className="mod-search-bar"
            onSubmit={(e) => {
              e.preventDefault();
              runModrinthSearch(mrQuery);
            }}
          >
            <input
              type="text"
              placeholder={`${label}を検索`}
              value={mrQuery}
              onChange={(e) => setMrQuery(e.target.value)}
            />
            <button type="submit" className="btn btn-primary" disabled={mrSearching}>
              <Search size={15} />
              {mrSearching ? "検索中..." : "検索"}
            </button>
          </form>

          {renderSearchResults(mrResults, mrSearching, "modrinth")}
        </div>
      ) : subView === "library" ? (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10 }}>
            <h3 className="form-section-title" style={{ marginBottom: 0 }}>
              共有ライブラリ ({sortedLibMods.length})
            </h3>
            <button
              type="button"
              className="btn btn-primary"
              disabled={libApplying || libSelectedIds.size === 0}
              onClick={handleApplyFromLibrary}
            >
              <Download size={14} />
              {libApplying ? "追加中..." : `追加 (${libSelectedIds.size})`}
            </button>
          </div>

          {libLoading ? (
            <div style={{ padding: "24px 0", textAlign: "center", color: "var(--text-muted)" }}>
              読み込み中...
            </div>
          ) : sortedLibMods.length === 0 ? (
            <div style={{ padding: "24px 0", textAlign: "center", color: "var(--text-muted)" }}>
              ライブラリに {label} なし
            </div>
          ) : (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    <th style={{ width: 48 }}>
                      <input
                        type="checkbox"
                        checked={
                          sortedLibMods.length > 0 &&
                          libSelectedIds.size === sortedLibMods.length
                        }
                        onChange={(e) => {
                          if (e.target.checked) {
                            setLibSelectedIds(new Set(sortedLibMods.map((m) => m.id)));
                          } else {
                            setLibSelectedIds(new Set());
                          }
                        }}
                        style={{ accentColor: "var(--accent)", width: 16, height: 16 }}
                      />
                    </th>
                    <th>名前</th>
                    <th>対応</th>
                    <th>区分</th>
                  </tr>
                </thead>
                <tbody>
                  {sortedLibMods.map((m) => {
                    const matched =
                      m.serverType === instance.serverType &&
                      m.mcVersion === instance.mcVersion;
                    const installed = mods.some((x) => x.filename === m.filename);
                    const checked = libSelectedIds.has(m.id);
                    return (
                      <tr key={m.id}>
                        <td>
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(e) => {
                              setLibSelectedIds((prev) => {
                                const next = new Set(prev);
                                if (e.target.checked) next.add(m.id);
                                else next.delete(m.id);
                                return next;
                              });
                            }}
                            style={{ accentColor: "var(--accent)", width: 16, height: 16 }}
                          />
                        </td>
                        <td>
                          <div style={{ fontWeight: 600, display: "flex", alignItems: "center", gap: 6 }}>
                            <span>{m.title}</span>
                            {matched && <span className="badge">互換</span>}
                            {installed && <span className="badge">導入済</span>}
                          </div>
                          <div
                            style={{
                              fontSize: 11.5,
                              color: "var(--text-muted)",
                              fontFamily: "var(--font-mono)",
                            }}
                          >
                            {m.filename}
                          </div>
                        </td>
                        <td>
                          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                            {m.serverType && (
                              <span className="badge">
                                {SERVER_TYPE_LABEL[m.serverType]}
                              </span>
                            )}
                            {m.mcVersion && (
                              <span className="badge">{m.mcVersion}</span>
                            )}
                          </div>
                        </td>
                        <td>
                          <span className="badge">
                            {sideModeLabel(m.serverSide, m.clientSide)}
                          </span>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      ) : !cfHasKey || cfEditingKey ? (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 12, maxWidth: 560 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 8, fontWeight: 700 }}>
            <KeyRound size={16} color="var(--accent)" />
            CurseForge API キー
          </div>
          <a
            href="https://console.curseforge.com/"
            target="_blank"
            rel="noreferrer"
            style={{ fontSize: 12.5 }}
          >
            https://console.curseforge.com/
          </a>
          <form className="mod-search-bar" onSubmit={handleSaveCfKey}>
            <input
              type="password"
              placeholder="API キー"
              value={cfApiKeyInput}
              onChange={(e) => setCfApiKeyInput(e.target.value)}
            />
            <button type="submit" className="btn btn-primary">
              保存
            </button>
            {cfHasKey && (
              <button
                type="button"
                className="btn"
                onClick={() => setCfEditingKey(false)}
              >
                キャンセル
              </button>
            )}
          </form>
        </div>
      ) : (
        <div className="card" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <form
            className="mod-search-bar"
            onSubmit={(e) => {
              e.preventDefault();
              runCurseforgeSearch(cfQuery);
            }}
          >
            <input
              type="text"
              placeholder={`${label}を検索`}
              value={cfQuery}
              onChange={(e) => setCfQuery(e.target.value)}
            />
            <button type="submit" className="btn btn-primary" disabled={cfSearching}>
              <Search size={15} />
              {cfSearching ? "検索中..." : "検索"}
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => setCfEditingKey(true)}
              title="API キー変更"
            >
              <KeyRound size={15} />
            </button>
          </form>

          {renderSearchResults(cfResults, cfSearching, "curseforge")}
        </div>
      )}
    </div>
  );
}
