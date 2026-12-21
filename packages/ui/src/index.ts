// @lambdaorm/oversight-ui: importing it defines the elements (docs/OVERSIGHT.md §12).
export { OvStatus } from './ov-status.ts'
export { OvNode } from './ov-node.ts'
export { OvServices } from './ov-services.ts'
export { COLORS } from './colors.ts'
export { createClient, OversightError, segment, type Action, type TokenSource } from './client.ts'
export { byLayer, countByState, matches, missingDependencies, textOf } from './text.ts'
export type { Dependency, Instance, LogLine, NetworkAddress, Port, ServiceStatus, State, Status, Text } from './types.ts'
