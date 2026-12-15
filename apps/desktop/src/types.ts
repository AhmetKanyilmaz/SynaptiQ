export type Page = "chat" | "documents" | "models" | "settings";

export type ProviderId =
  | "native"
  | "ollama"
  | "openai"
  | "gemini"
  | "anthropic"
  | "openai-compatible";

export type NativeMetrics = { generatedTokens?: number; totalMs?: number;
  stopReason?: string | null;
  cpuBackend: "portable" | "avx2" | "cuda";
  fallbackReasons: string[];
  modelLoadMs: number | null;
  promptTokensPerSecond: number | null;
  tokensPerSecond: number | null;
  firstVisibleTokenMs: number | null;
  gpu?: {
    name: string;
    driver: string;
    computeCapability: string;
    offloadedLayers: number;
    totalLayers: number;
    availableBytes: number;
    usedBytes: number;
  } | null;
};

export type AppSettings = {
  locale: "en" | "tr";
  setupCompleted: boolean;
  provider: ProviderId;
  model: string;
  endpoint: string;
  nativeModelPath: string | null;
  nativeThreads: number | null;
  nativePortableCpu?: boolean;
  nativeBackend?: "automatic" | "portable" | "avx2" | "cuda";
  nativeGpuLayers?: number | null;
  nativeThinking: boolean;
  nativeContextWindow: number;
  embeddingModel: string;
  topK: number;
  contextTokenBudget: number;
  contextWindow: number;
  maxOutputTokens: number;
  temperature: number;
  offlineMode: boolean;
  performanceProfile: PerformanceProfile;
  customContextTokens: number | null;
  customEmbeddingBatchSize: number | null;
  customGpuLayers: number | null;
};

export type SettingsResponse = AppSettings & {
  apiKeyConfigured: boolean;
  credentialStoreError: string | null;
};

export type IndexedDocument = {
  documentId: string;
  filename: string;
  fileType: string;
  fileHash: string;
  chunkCount: number;
  pageCount?: number | null;
  fileSize: number;
  sourceAvailable: boolean;
  importedAt: string;
};

export type Workspace = {
  id: string;
  name: string;
  createdAt: string;
};

export type ConversationSummary = {
  id: string;
  workspaceId: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  messageCount: number;
};

export type ChatMode = "automatic" | "general" | "document" | "fullContext";
export type TurnScope = { mode: ChatMode; documents: boolean; scope: ChatAttachment[] };
export type ChatAttachment = { fileSize?: number; documentId: string; filename: string };

export type ConversationMessage = { chat?: TurnScope | null;
  attachments?: ChatAttachment[];
  id: string;
  conversationId: string;
  position: number;
  role: "user" | "assistant";
  content: string;
  status: "complete" | "streaming" | "cancelled" | "error" | "interrupted";
  citations: Citation[];
  insufficientEvidence: boolean;
  error: string | null;
  createdAt: string;
};

export type DocumentChunkPreview = {
  chunkId: string;
  pageNumber: number | null;
  sectionTitle: string | null;
  text: string;
};

export type EmbeddingModelStatus = {
  id: string;
  dimensions: number;
  description: string;
  recommended: boolean;
  downloaded: boolean;
  integrityManifestAvailable: boolean;
  selected: boolean;
};

export type LocalModelInfo = {
  name: string;
  model: string;
  size: number;
  digest: string;
  modifiedAt: string;
  details: {
    parentModel: string;
    format: string;
    family: string;
    families: string[] | null;
    parameterSize: string;
    quantizationLevel: string;
  };
};

export type NativeModel = {
  id: string;
  name: string;
  architecture: string;
  parameters?: number | null;
  quantization?: string | null;
  bytes: number;
  path?: string | null;
  state: "available" | "installed" | "missing" | "paused";
  external: boolean;
  recommended: boolean;
  repository?: string | null;
  license?: string | null;
  estimatedRamBytes?: number | null;
  estimatedVramBytes?: number | null;
};

export type NativeModelLibrary = {
  storagePath: string;
  models: NativeModel[];
  managedBytes: number;
  availableDiskBytes: number | null;
};

export type NativeModelProgress = {
  id: string;
  downloadedBytes: number;
  totalBytes: number;
  bytesPerSecond: number | null;
  etaSeconds: number | null;
};

export type NativeModelSource = {
  name: string;
  url: string;
  bytes: number;
  sha256: string;
};

export type SystemOverview = {
  totalMemoryBytes: number;
  availableMemoryBytes: number;
  availableDiskBytes: number | null;
  cpuCores: number;
  ollamaInstalled: boolean;
  ollamaVersion: string | null;
  ollamaRunning: boolean;
  ollamaError: string | null;
  installedModels: LocalModelInfo[];
};

export type GpuVendor = "nvidia" | "amd" | "intel" | "apple" | "unknown";

export type GpuInfo = {
  vendor: GpuVendor;
  name: string | null;
  vramBytes: number | null;
  unifiedMemory: boolean;
  source: string;
};

export type HardwareProfile = {
  cpu: {
    architecture: string;
    brand: string | null;
    logicalCores: number | null;
    physicalCores: number | null;
  };
  memory: {
    totalBytes: number | null;
    availableBytes: number | null;
  };
  disk: {
    totalBytes: number | null;
    availableBytes: number | null;
  };
  gpus: GpuInfo[];
  detectionNotes: string[];
};

export type PerformanceProfile =
  | "economy"
  | "balanced"
  | "performance"
  | "custom";

export type ModelFit =
  | "gpu"
  | "hybrid"
  | "cpuOnly"
  | "insufficient"
  | "unknown";

export type AccelerationMode = "cpu" | "gpu" | "hybrid" | "unknown";

export type GpuOffloadPolicy = "auto" | "disabled" | "maximum";

export type PerformanceTuning = {
  profile: PerformanceProfile;
  contextTokens: number;
  embeddingBatchSize: number;
  memoryReservePercent: number;
  gpuOffload: GpuOffloadPolicy;
  gpuLayers: number | null;
};

export type CustomPerformanceTuning = {
  contextTokens?: number | null;
  embeddingBatchSize?: number | null;
  gpuLayers?: number | null;
};

export type ModelRecommendation = {
  id: string;
  displayName: string;
  parameterSize: string;
  quantization: string;
  estimatedWeightBytes: number;
  estimatedContextBytes: number;
  estimatedTotalBytes: number;
  minimumTotalMemoryBytes: number;
  fit: ModelFit;
  estimatedGpuLayers: number | null;
  recommended: boolean;
  reasons: string[];
};

export type HardwareRecommendations = {
  hardware: HardwareProfile;
  tuning: PerformanceTuning;
  acceleration: AccelerationMode;
  gpuAccelerationAvailable: boolean;
  gpuAccelerationGuaranteed: boolean;
  usableMemoryBytes: number | null;
  usableVramBytes: number | null;
  unifiedMemory: boolean;
  recommendedEmbeddingBatchSize: number;
  models: ModelRecommendation[];
  recommendedModelId: string | null;
  notes: string[];
};

export type ModelDownloadEvent = {
  requestId: string;
  modelId: string;
  status: string;
  completedBytes: number | null;
  totalBytes: number | null;
  asset: string | null;
  error?: string;
};

export type IndexStatus =
  | "indexing"
  | "indexed"
  | "alreadyIndexed"
  | "reindexed"
  | "failed";

export type IndexProgress = {
  requestId: string;
  filename: string;
  completed: number;
  total: number;
  status: IndexStatus;
  error: string | null;
};

export type IndexFileResult = { fileSize?: number;
  filename: string;
  documentId: string | null;
  chunks: number;
  status: IndexStatus;
  error: string | null;
};

export type Citation = {
  contextOnly?: boolean;
  sourceId: string;
  documentId: string;
  chunkId: string;
  filename: string;
  pageNumber: number | null;
  excerpt: string;
  sourceAvailable: boolean;
};

export type RagAnswer = {
  answer: string;
  citations: Citation[];
  insufficientEvidence: boolean;
};

export type ChatTurn = {
  question: string;
  answer: string;
};

export type ChatRequest = { mode?: ChatMode; scopeIds?: string[]; previousDocument?: boolean;
  documentIds?: string[];
  generationId: string;
  workspaceId: string;
  conversationId: string;
  userMessageId: string;
  assistantMessageId: string;
  editMessageId: string | null;
  question: string;
  confirmRemote: boolean;
  model: string;
  provider?: ProviderId;
};

export type NativeChatStage = "searchingDocuments" | "nativeLoading" | "nativePreparing" | "nativeEvaluating" | "nativeThinkingStage" | "nativeGenerating";

export type ChatEvent =
  | { generationId: string; kind: NativeChatStage }
  | { generationId: string; kind: "text"; text: string }
  | { generationId: string; kind: "completed"; answer: RagAnswer }
  | { generationId: string; kind: "stopped" }
  | { generationId: string; kind: "error"; error: string };

export type ProviderStatus = {
  provider: string;
  model: string;
  available: boolean;
  remote: boolean;
};
