/**
 * Error model aligned with the Rust `ClientError` enum.
 * `kind` carries the rust variant name; HTTP status maps to the closest one.
 */
export enum ClientErrorKind {
  InvalidPassword = 'InvalidPassword',
  Forbidden = 'Forbidden',
  TokenExpired = 'TokenExpired',
  NetworkBroken = 'NetworkBroken',
  TopicNotFound = 'TopicNotFound',
  TopicKnockNotFound = 'TopicKnockNotFound',
  ChatLogNotFound = 'ChatLogNotFound',
  InvalidContent = 'InvalidContent',
  ConversationNotFound = 'ConversationNotFound',
  UserNotFound = 'UserNotFound',
  KickOffByOtherClient = 'KickOffByOtherClient',
  StdError = 'StdError',
  WebsocketError = 'WebsocketError',
  HTTP = 'HTTP',
  /** http 429: the server rate limited the call (rust RateLimited) */
  RateLimited = 'RateLimited',
  UserCancel = 'UserCancel',
  Storage = 'Storage',
  Other = 'Other'
}

export class ClientError extends Error {
  readonly kind: ClientErrorKind
  /** http status when the error came from a response, else 0 */
  readonly status: number
  /** wait advised by the server for a RateLimited error (ms), else 0 */
  readonly retryAfterMs: number

  constructor(kind: ClientErrorKind, message: string, status: number = 0, retryAfterMs: number = 0) {
    super(message)
    this.kind = kind
    this.status = status
    this.retryAfterMs = retryAfterMs
  }

  /** map an http status + body message to the rust error kinds */
  static fromStatus(status: number, message: string, retryAfterMs: number = 0): ClientError {
    if (status === 401) {
      return new ClientError(ClientErrorKind.TokenExpired, message || 'auth: invalid token', status)
    }
    if (status === 403) {
      return new ClientError(ClientErrorKind.Forbidden, message || 'auth: forbidden', status)
    }
    if (status === 404) {
      return new ClientError(ClientErrorKind.HTTP, `not found: ${message}`, status)
    }
    if (status === 429) {
      return new ClientError(ClientErrorKind.RateLimited, 'too many requests', status, retryAfterMs)
    }
    return new ClientError(ClientErrorKind.HTTP, message || `http ${status}`, status)
  }

  static network(message: string): ClientError {
    return new ClientError(ClientErrorKind.NetworkBroken, message)
  }

  static cancel(message: string = 'cancel: user cancel'): ClientError {
    return new ClientError(ClientErrorKind.UserCancel, message)
  }
}

/**
 * `Retry-After` (RFC 9110) as milliseconds from now: either delta-seconds or
 * an HTTP-date. 0 when absent or invalid (the caller then backs off on its own).
 */
export function parseRetryAfter(value: string | undefined): number {
  if (value === undefined) {
    return 0
  }
  const raw = value.trim()
  if (raw === '') {
    return 0
  }
  const secs = Number(raw)
  if (Number.isFinite(secs) && secs >= 0) {
    return secs * 1000
  }
  const at = Date.parse(raw)
  if (Number.isNaN(at)) {
    return 0
  }
  return Math.max(0, at - Date.now())
}
