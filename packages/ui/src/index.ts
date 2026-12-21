// @lambdaorm/oversight-ui: importing it defines the elements (docs/OVERSIGHT.md §12).
export { OvStatus } from './ov-status.ts'
export { createClient, OversightError, type TokenSource } from './client.ts'
export { byLayer, countByState, matches, missingDependencies, textOf } from './text.ts'
export type { Dependency, ServiceStatus, State, Status, Text } from './types.ts'
