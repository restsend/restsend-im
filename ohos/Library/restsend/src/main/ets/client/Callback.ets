import { ChatRequest } from '../model/ChatRequest'

/** Per-message send callbacks. Assign the fields you care about. */
export class SendCallback {
  onSent: (req: ChatRequest) => void = (req: ChatRequest): void => {}
  onAck: (req: ChatRequest) => void = (req: ChatRequest): void => {}
  onFail: (reason: string) => void = (reason: string): void => {}
  /** upload progress for attachment sends */
  onProgress: (sent: number, total: number) => void = (sent: number, total: number): void => {}
}

/** download_file callbacks, parity with rust DownloadCallback */
export class DownloadCallback {
  onProgress: (sent: number, total: number) => void = (sent: number, total: number): void => {}
  /** path of the written file */
  onSuccess: (path: string) => void = (path: string): void => {}
  onFail: (reason: string) => void = (reason: string): void => {}
}

/** Returned by ClientEvents.onTopicMessage. */
export interface MessageStatus {
  hasRead: boolean
  unreadCountable: boolean
}

/** Async result of syncConversations (rust `SyncConversationsCallback::on_success`). */
export interface SyncResult {
  updatedAt: string
  lastRemovedAt: string
  count: number
  total: number
}

/** Optional knobs of syncConversations (rust method arguments). */
export interface SyncConversationsOptions {
  /** incremental cursor; defaults to the last cursor kept by the client */
  updatedAt?: string
  /** upper bound cursor for the first page (rust `before_updated_at`) */
  beforeUpdatedAt?: string
  /** conversation category filter */
  category?: string
  /** stop after this many remote conversations (0 = unlimited) */
  syncMaxCount?: number
  /** also fetch chat logs for the synced conversations */
  syncLogs?: boolean
  /** per-conversation chat log page size */
  syncLogsLimit?: number
  /** only sync chat logs for the N most recently updated conversations */
  syncLogsMaxCount?: number
  /** soft-deletion cursor */
  lastRemovedAt?: string
}

export interface SyncChatLogsResult {
  topicId: string
  hasMore: boolean
  lastSeq: number
  count: number
}
