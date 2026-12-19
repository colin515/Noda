export type ResourceProfile = "heavy_apps_3d" | "balanced" | "agent_max_afk";

export type GuardDecisionKind = "allow" | "block";

export interface GuardDecision {
  decision: GuardDecisionKind;
  category?:
    | "app_uninstall_or_wipe"
    | "credential_store_access"
    | "system_destruction"
    | "vault_exfiltration"
    | "obfuscated_dangerous_command";
  rule_id?: string;
  reason?: string;
}

export interface HardwareSpec {
  gpu_name: string;
  gpu_vendor: string;
  vram_mb: number;
  total_ram_mb: number;
  cpu_cores: number;
  cpu_brand: string;
  measured_tokens_per_sec?: number;
}

export interface ModelCandidate {
  tag: string;
  display_name: string;
  quantization: string;
  estimated_vram_mb: number;
  estimated_ram_mb: number;
  min_vram_mb: number;
  fallback_tag: string;
  summary: string;
}

export interface BenchmarkRecommendation {
  hardware: HardwareSpec;
  recommended: ModelCandidate;
  fallback: ModelCandidate;
  alternatives: ModelCandidate[];
  reserved_vram_headroom_mb: number;
  reserved_ram_headroom_mb: number;
  estimated_tokens_per_sec: number;
  rationale: string;
}

export interface SlotLease {
  slot_id: string;
  chat_id: string;
  agent_label: string;
  model: string;
  started_at: string;
}

export interface SlotStatusSnapshot {
  profile: ResourceProfile;
  active_slots: number;
  max_safe_slots: number;
  queued_count: number;
  afk_queued_count: number;
  active_leases: SlotLease[];
  should_unload_idle_models: boolean;
  ollama_env_config: Record<string, string>;
}

export interface PlannedStep {
  step: number;
  goal: string;
  tool: string;
  estimated_tokens: number;
}

export interface PromptPlan {
  original_prompt: string;
  optimized_prompt: string;
  filler_chars_removed: number;
  steps: PlannedStep[];
  estimated_input_tokens: number;
  estimated_output_tokens: number;
  estimated_seconds: number;
  requires_preview: boolean;
}

export interface TraceEntry {
  id: string;
  chat_id: string;
  turn_id: string;
  goal: string;
  chosen_step: string;
  tool_name: string;
  command_or_args: string;
  result_summary: string;
  status: "running" | "ok" | "blocked" | "error" | "rolled_back";
  created_at: string;
  snapshot_id?: string;
  unified_diff?: string;
  file_path?: string;
}

export interface DotAgent {
  id: string;
  name: string;
  description: string;
  icon: string;
  model: string;
  soulMd: string;
  agentsMd: string;
  createdAt: string;
}

export interface CustomSkill {
  id: string;
  name: string;
  description: string;
  instructions: string;
  steps: PlannedStep[];
  createdAt: string;
  updatedAt: string;
}

export interface ScheduledAutomation {
  id: string;
  name: string;
  cronExpression: string;
  timezone: string;
  prompt: string;
  dotId?: string;
  deliverToTelegram: boolean;
  enabled: boolean;
  lastRunAt?: string;
  nextRunLabel?: string;
}

export interface MemoryItem {
  id: string;
  fact: string;
  tags: string[];
  priority: number;
  created_at: string;
  last_used_at: string;
}

export interface EphemeralSecretPrompt {
  requestId: string;
  kind: "password" | "two_factor_code" | "api_token_once";
  bindingLabel: string;
  domainOrProcess: string;
  requestedByAgent: string;
  ttlSeconds: number;
}

export interface TelegramConfig {
  connected: boolean;
  botUsername: string;
  ownerUserId: string;
  liveViewEnabled: boolean;
  liveViewDiffThreshold: number;
  setupMode: "manual" | "automated";
}

export interface CompatManifest {
  schemaVersion: number;
  nodaVersion: string;
  minSupportedOpenClawVersion: string;
  maxSupportedOpenClawVersion: string;
  recommendedOpenClawVersion: string;
  requiredNodeRange: string;
  releaseNotes: string;
  breakingChanges: string[];
}

export interface ExecutionPlanStep {
  index: number;
  title: string;
  goal: string;
  done_criteria: string;
  status: "pending" | "in_progress" | "done" | "skipped" | "failed";
  summary?: string;
}

export interface AskUserRequest {
  request_id: string;
  question: string;
  options: string[];
  context?: string;
}

export interface HudStateSnapshot {
  status: "idle" | "running" | "paused" | "waiting_user" | "completed";
  goal: string;
  current_step_label: string;
  current_step_index: number;
  total_steps: number;
  plan_steps: ExecutionPlanStep[];
  recent_actions: Array<{ tool: string; summary: string; status: string }>;
  mini_chat: Array<{ role: "user" | "agent"; text: string }>;
  pending_question: AskUserRequest | null;
  completion_summary?: string | null;
  ignore_user_mouse: boolean;
  pause_hotkey: string;
}

export interface CursorOverlayState {
  visible: boolean;
  controlling: boolean;
  status: "idle" | "running" | "paused" | "waiting_user";
  x: number;
  y: number;
  clicking: boolean;
  action_label: string;
  ignore_user_mouse: boolean;
  pause_hotkey: string;
}

export interface LanHostStatus {
  running: boolean;
  port: number;
  urls: string[];
  primary_url: string;
  viewer_count: number;
  user_takeover: boolean;
  error?: string | null;
}

export interface NodaSettings {
  theme: "dark" | "light";
  activeModel: string;
  fallbackModel: string;
  resourceProfile: ResourceProfile;
  alwaysRunImmediately: boolean;
  pauseHotkey: string;
  pauseHotkeyDisableIn3dApps: boolean;
  agentVirtualPointerEnabled: boolean;
  ignoreUserMouseWhileWorking: boolean;
  screenBorderGlowEnabled: boolean;
  showMiniHudWhileControlling: boolean;
  useIsolatedBrowserProfile: boolean;
  taskCompleteNotificationEnabled: boolean;
  stepIsolatedLongTasks: boolean;
  memoryTokenBudget: number;
  ollamaBaseUrl: string;
  openClawGatewayUrl: string;
  openClawVersion: string;
  ollamaVersion: string;
  nodaVersion: string;
  safeModeActive: boolean;
  telegram: TelegramConfig;
}


