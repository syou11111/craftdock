import { Archive, Box, FolderArchive, Library, Plus } from "lucide-react";
import {
  SERVER_TYPE_LABEL,
  type ArchivedInstance,
  type InstanceConfig,
  type ServerStatus,
} from "../types";

interface SidebarProps {
  instances: InstanceConfig[];
  archivedInstances: ArchivedInstance[];
  selectedId: string | null;
  selectedArchivedId: string | null;
  showingLibrary: boolean;
  runningInstanceId: string | null;
  serverStatus: ServerStatus;
  onSelect: (id: string) => void;
  onSelectArchived: (id: string) => void;
  onOpenLibrary: () => void;
  onOpenCreate: () => void;
  onOpenImportModpack: () => void;
}

export function Sidebar({
  instances,
  archivedInstances,
  selectedId,
  selectedArchivedId,
  showingLibrary,
  runningInstanceId,
  serverStatus,
  onSelect,
  onSelectArchived,
  onOpenLibrary,
  onOpenCreate,
  onOpenImportModpack,
}: SidebarProps) {
  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <div className="brand-icon">
          <Box size={19} />
        </div>
        <div>
          <div className="brand-title">CraftDock</div>
        </div>
      </div>

      <div style={{ padding: "10px 10px 0" }}>
        <button
          type="button"
          className={`instance-item ${showingLibrary ? "active" : ""}`}
          onClick={onOpenLibrary}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8, fontWeight: 600 }}>
            <Library size={16} color="var(--accent)" />
            共有ライブラリ
          </div>
        </button>
      </div>

      <div className="sidebar-section-label">
        サーバー ({instances.length})
      </div>

      <div className="instance-list">
        {instances.length === 0 ? (
          <div
            style={{
              padding: "12px",
              fontSize: 12.5,
              color: "var(--text-muted)",
            }}
          >
            サーバーなし
          </div>
        ) : (
          instances.map((inst) => {
            const isActiveInstance = inst.id === runningInstanceId;
            const dotClass = isActiveInstance
              ? `status-dot ${serverStatus}`
              : "status-dot";
            return (
              <button
                key={inst.id}
                type="button"
                className={`instance-item ${
                  inst.id === selectedId && !selectedArchivedId && !showingLibrary ? "active" : ""
                }`}
                onClick={() => onSelect(inst.id)}
              >
                <div className="instance-item-info">
                  <div className="instance-item-name">{inst.name}</div>
                  <div className="instance-item-meta">
                    <span>{SERVER_TYPE_LABEL[inst.serverType]}</span>
                    <span>•</span>
                    <span>{inst.mcVersion}</span>
                  </div>
                </div>
                <span className={dotClass} />
              </button>
            );
          })
        )}

        {archivedInstances.length > 0 && (
          <div className="archived-section">
            <div
              className="sidebar-section-label"
              style={{ padding: "8px 6px 6px" }}
            >
              アーカイブ ({archivedInstances.length})
            </div>
            {archivedInstances.map((arch) => (
              <button
                key={arch.id}
                type="button"
                className={`instance-item ${
                  arch.id === selectedArchivedId && !showingLibrary ? "active" : ""
                }`}
                onClick={() => onSelectArchived(arch.id)}
              >
                <div className="instance-item-info">
                  <div className="instance-item-name" style={{ color: "var(--text-secondary)" }}>
                    {arch.name}
                  </div>
                  <div className="instance-item-meta">
                    <span>{SERVER_TYPE_LABEL[arch.serverType]}</span>
                    <span>•</span>
                    <span>{arch.mcVersion}</span>
                  </div>
                </div>
                <Archive size={13} color="var(--text-muted)" />
              </button>
            ))}
          </div>
        )}
      </div>

      <div className="sidebar-footer">
        <button
          type="button"
          className="btn btn-primary btn-block"
          onClick={onOpenCreate}
        >
          <Plus size={16} />
          新規サーバー
        </button>
        <button
          type="button"
          className="btn btn-block"
          onClick={onOpenImportModpack}
        >
          <FolderArchive size={15} />
          Modパック読み込み
        </button>
      </div>
    </aside>
  );
}
