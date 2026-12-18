import React from "react";
import {
  Bot,
  Clock,
  Cpu,
  MessageSquarePlus,
  PanelLeftClose,
  PanelLeftOpen,
  Plug,
  Search,
  Settings,
  ShieldAlert,
  Sparkles,
  Wrench,
} from "lucide-react";
import { useNodaStore, type NavSection } from "../stores/nodaStore";
import { BrandMark } from "./BrandMark";

const NAV_ITEMS: Array<{ id: NavSection; label: string; icon: React.FC<{ className?: string }> }> = [
  { id: "dots", label: "Dots", icon: Bot },
  { id: "automations", label: "Automations", icon: Clock },
  { id: "skills", label: "Skills", icon: Wrench },
  { id: "connectors", label: "Connectors", icon: Plug },
  { id: "settings", label: "Settings", icon: Settings },
];

export const Sidebar: React.FC = () => {
  const {
    sidebarOpen,
    toggleSidebar,
    activeSection,
    setSection,
    chats,
    activeChatId,
    selectChat,
    newChat,
    searchQuery,
    setSearchQuery,
    settings,
    skills,
    queuedRuns,
  } = useNodaStore();

  if (!sidebarOpen) {
    return (
      <div className="flex flex-col items-center py-3 px-2 border-r border-[var(--noda-border)] bg-[var(--noda-sidebar)]">
        <button
          onClick={toggleSidebar}
          className="p-2 rounded-lg hover:bg-[var(--noda-surface)] text-[var(--noda-muted)] hover:text-[var(--noda-text)] transition"
          title="Expand sidebar"
        >
          <PanelLeftOpen className="w-5 h-5" />
        </button>
        <button
          onClick={() => newChat()}
          className="mt-2 p-2 rounded-lg hover:bg-[var(--noda-surface)] text-[var(--noda-muted)] hover:text-[var(--noda-text)] transition"
          title="New Chat"
        >
          <MessageSquarePlus className="w-5 h-5" />
        </button>
      </div>
    );
  }

  const filteredChats = chats.filter((c) =>
    c.title.toLowerCase().includes(searchQuery.trim().toLowerCase()),
  );

  return (
    <aside className="w-[260px] shrink-0 flex flex-col h-full bg-[var(--noda-sidebar)] border-r border-[var(--noda-border)] select-none">
      {/* Top Header */}
      <div className="flex items-center justify-between px-3 pt-3 pb-2">
        <button
          onClick={() => setSection("chat")}
          className="flex items-center gap-2.5 px-1.5 py-1 rounded-lg hover:bg-[var(--noda-surface)] transition"
        >
          <BrandMark size={24} />
          <div className="text-left leading-tight">
            <div className="text-sm font-semibold tracking-tight">Noda</div>
            <div className="text-[10px] text-[var(--noda-muted)]">Powered by OpenClaw</div>
          </div>
        </button>
        <button
          onClick={toggleSidebar}
          className="p-1.5 rounded-lg hover:bg-[var(--noda-surface)] text-[var(--noda-muted)] hover:text-[var(--noda-text)] transition"
          title="Collapse sidebar"
        >
          <PanelLeftClose className="w-4 h-4" />
        </button>
      </div>

      {/* New Chat Button */}
      <div className="px-3 pb-2">
        <button
          onClick={() => newChat()}
          className="w-full flex items-center gap-2.5 px-3 py-2 rounded-xl text-sm font-medium bg-[var(--noda-surface)] hover:bg-[var(--noda-surface-hover)] transition"
        >
          <MessageSquarePlus className="w-4 h-4 text-[#10a37f]" />
          <span>New Chat</span>
        </button>
      </div>

      {/* Search History */}
      <div className="px-3 pb-2">
        <div className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg bg-[var(--noda-bg)]/60 border border-[var(--noda-border)]">
          <Search className="w-3.5 h-3.5 text-[var(--noda-muted)]" />
          <input
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="Search chats..."
            className="w-full bg-transparent text-xs outline-none placeholder:text-[var(--noda-muted)]"
          />
        </div>
      </div>

      {/* Core Navigation */}
      <nav className="px-2 py-1 space-y-0.5">
        {NAV_ITEMS.map(({ id, label, icon: Icon }) => {
          const active = activeSection === id;
          return (
            <button
              key={id}
              onClick={() => setSection(id)}
              className={`w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-sm transition ${
                active
                  ? "bg-[var(--noda-surface)] text-[var(--noda-text)] font-medium"
                  : "text-[var(--noda-muted)] hover:bg-[var(--noda-surface)]/60 hover:text-[var(--noda-text)]"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon className="w-4 h-4" />
                {label}
              </span>
              {id === "skills" && (
                <span className="text-[10px] px-1.5 py-0.5 rounded bg-[var(--noda-bg)] text-[var(--noda-muted)]">
                  {skills.length}
                </span>
              )}
              {id === "connectors" && settings.telegram.connected && (
                <span className="w-2 h-2 rounded-full bg-[#10a37f]" title="Telegram Connected" />
              )}
            </button>
          );
        })}
      </nav>

      {/* Chat History List */}
      <div className="mt-3 px-3 flex items-center justify-between text-[11px] uppercase tracking-wider text-[var(--noda-muted)]">
        <span>Recent Chats</span>
        {queuedRuns.length > 0 && (
          <span className="text-[10px] text-amber-400 font-medium">{queuedRuns.length} queued</span>
        )}
      </div>
      <div className="flex-1 overflow-y-auto px-2 py-1.5 space-y-0.5">
        {filteredChats.map((chat) => {
          const isSelected = activeSection === "chat" && chat.id === activeChatId;
          return (
            <button
              key={chat.id}
              onClick={() => selectChat(chat.id)}
              className={`w-full text-left truncate px-2.5 py-2 rounded-lg text-xs transition ${
                isSelected
                  ? "bg-[var(--noda-surface)] text-[var(--noda-text)] font-medium"
                  : "text-[var(--noda-muted)] hover:bg-[var(--noda-surface)]/50 hover:text-[var(--noda-text)]"
              }`}
            >
              {chat.title}
            </button>
          );
        })}
      </div>

      {/* Bottom Status Pill */}
      <div className="p-3 border-t border-[var(--noda-border)] space-y-1.5">
        {settings.safeModeActive && (
          <div className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-amber-500/15 text-amber-300 text-xs font-medium">
            <ShieldAlert className="w-3.5 h-3.5 shrink-0" />
            <span>Safe Mode Active</span>
          </div>
        )}
        <div className="flex items-center justify-between text-[11px] text-[var(--noda-muted)]">
          <span className="flex items-center gap-1.5 truncate">
            <Cpu className="w-3.5 h-3.5 text-[#10a37f]" />
            <span className="truncate">{settings.activeModel}</span>
          </span>
          <span className="flex items-center gap-1 text-[10px] px-1.5 py-0.5 rounded bg-[var(--noda-surface)]">
            <Sparkles className="w-2.5 h-2.5 text-[#10a37f]" />
            Local
          </span>
        </div>
      </div>
    </aside>
  );
};
