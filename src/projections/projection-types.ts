export interface ProjectionIssue {
  path: string;
  code: string;
  classification: 'representation-change' | 'not-enforced' | 'unsupported' | 'annotation-only';
  detail: string;
  retainedInSource: true;
}
