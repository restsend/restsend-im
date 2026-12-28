import { Conversation } from '../model/Conversation'
import { ChatRequest } from '../model/ChatRequest'
import { MessageStatus } from './Callback'

/**
 * Client event sink. Create once, assign the handlers you need:
 *
 *   client.events.onConnected = (): void => { ... }
 *   client.events.onTopicMessage = (topicId: string, m: ChatRequest): MessageStatus => {
 *     return { hasRead: false, unreadCountable: true }
 *   }
 */
export class ClientEvents {
  onConnected: () => void = (): void => {}
  onConnecting: () => void = (): void => {}
  onBroken: (reason: string) => void = (reason: string): void => {}
  onTokenExpired: (reason: string) => void = (reason: string): void => {}
  onKickoff: (reason: string) => void = (reason: string): void => {}
  onPingFailed: (reason: string) => void = (reason: string): void => {}
  /**
   * a server call was rate limited (http 429); the sdk waits `retryAfterMs`
   * before retry `attempt` (1-based) on its own. Rust on_rate_limited.
   */
  onRateLimited: (retryAfterMs: number, attempt: number) => void =
    (retryAfterMs: number, attempt: number): void => {}
  /** return MessageStatus to control read/unread handling of this frame */
  onTopicMessage: (topicId: string, message: ChatRequest) => MessageStatus =
    (topicId: string, message: ChatRequest): MessageStatus => {
      const s: MessageStatus = { hasRead: false, unreadCountable: true }
      return s
    }
  onTopicRead: (topicId: string, message: ChatRequest) => void =
    (topicId: string, message: ChatRequest): void => {}
  onTopicTyping: (topicId: string, message: string) => void =
    (topicId: string, message: string): void => {}
  onConversationsUpdated: (conversations: Conversation[], total: number) => void =
    (conversations: Conversation[], total: number): void => {}
  onConversationRemoved: (topicId: string) => void = (topicId: string): void => {}
  /** convenience: chat logs of one topic changed (new message, ack, recall) */
  onLogsChanged: (topicId: string) => void = (topicId: string): void => {}
  /** server-initiated system frames; return a request to send it back */
  onSystemRequest: (message: ChatRequest) => ChatRequest | undefined =
    (message: ChatRequest): ChatRequest | undefined => undefined
  /** anything the sdk did not handle; return a request to send it back */
  onUnknownRequest: (message: ChatRequest) => ChatRequest | undefined =
    (message: ChatRequest): ChatRequest | undefined => undefined

  /** rust/android naming alias of onBroken */
  get onNetBroken(): (reason: string) => void {
    return this.onBroken
  }

  set onNetBroken(handler: (reason: string) => void) {
    this.onBroken = handler
  }

  /** rust/android naming alias of onTopicMessage */
  get onNewMessage(): (topicId: string, message: ChatRequest) => MessageStatus {
    return this.onTopicMessage
  }

  set onNewMessage(handler: (topicId: string, message: ChatRequest) => MessageStatus) {
    this.onTopicMessage = handler
  }

  /** rust/android naming alias of onKickoff */
  get onKickoffByOtherClient(): (reason: string) => void {
    return this.onKickoff
  }

  set onKickoffByOtherClient(handler: (reason: string) => void) {
    this.onKickoff = handler
  }
}
