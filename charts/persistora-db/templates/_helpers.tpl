{{/* Chart name. */}}
{{- define "persistora.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/* Fully qualified app name (max 63 chars, DNS-1123). */}}
{{- define "persistora.fullname" -}}
{{- if .Values.fullnameOverride }}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- $name := default .Chart.Name .Values.nameOverride }}
{{- if contains $name .Release.Name }}
{{- .Release.Name | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" }}
{{- end }}
{{- end }}
{{- end }}

{{- define "persistora.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{- end }}

{{- define "persistora.labels" -}}
helm.sh/chart: {{ include "persistora.chart" . }}
{{ include "persistora.selectorLabels" . }}
app.kubernetes.io/version: {{ .Values.image.tag | default .Chart.AppVersion | trunc 63 | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
app.kubernetes.io/part-of: persistora
{{- end }}

{{- define "persistora.selectorLabels" -}}
app.kubernetes.io/name: {{ include "persistora.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/* Selector for the API server pods only (not migration or test pods). */}}
{{- define "persistora.serverSelectorLabels" -}}
{{ include "persistora.selectorLabels" . }}
app.kubernetes.io/component: server
{{- end }}

{{- define "persistora.serviceAccountName" -}}
{{- if .Values.serviceAccount.create }}
{{- default (include "persistora.fullname" .) .Values.serviceAccount.name }}
{{- else }}
{{- default "default" .Values.serviceAccount.name }}
{{- end }}
{{- end }}

{{/* Image reference: registry/repository:tag[@digest]. A digest wins over the tag for pulling. */}}
{{- define "persistora.image" -}}
{{- $tag := .Values.image.tag | default .Chart.AppVersion -}}
{{- $repo := .Values.image.repository -}}
{{- if .Values.image.registry }}{{ $repo = printf "%s/%s" .Values.image.registry .Values.image.repository }}{{ end -}}
{{- if .Values.image.digest -}}
{{- printf "%s:%s@%s" $repo $tag .Values.image.digest -}}
{{- else -}}
{{- printf "%s:%s" $repo $tag -}}
{{- end -}}
{{- end }}

{{/*
Database connection env for a role. Args: (dict "db" <values> "ctx" $ "secretName" <default secret>).
Either a full URL from a Secret key, or host/port/name/user + password Secret (URL-safe
password required; percent-encode it otherwise, or use the URL form).
*/}}
{{- define "persistora.databaseEnv" -}}
{{- $db := .db -}}
{{- if $db.existingSecret }}
- name: PERSISTORA_DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ $db.existingSecret | quote }}
      key: {{ $db.urlKey | default "database-url" | quote }}
{{- else }}
{{- if not $db.passwordSecret.name }}
{{- fail (printf "%s: set existingSecret (full URL) or passwordSecret.name (password)" .path) }}
{{- end }}
{{- if not $db.host }}
{{- fail (printf "%s.host is required when existingSecret is not set" .path) }}
{{- end }}
- name: PERSISTORA_DB_PASSWORD
  valueFrom:
    secretKeyRef:
      name: {{ $db.passwordSecret.name | quote }}
      key: {{ $db.passwordSecret.key | default "password" | quote }}
{{- $params := list (printf "sslmode=%s" ($db.sslMode | default "prefer")) }}
{{- if .ca }}{{ $params = append $params "sslrootcert=/etc/persistora/db-ca/ca.crt" }}{{ end }}
- name: PERSISTORA_DATABASE_URL
  value: {{ printf "postgres://%s:$(PERSISTORA_DB_PASSWORD)@%s:%v/%s?%s" $db.user $db.host ($db.port | default 5432) ($db.name | default "cognivex") (join "&" $params) | quote }}
{{- end }}
{{- end }}

{{/* Whether a database CA bundle is mounted. */}}
{{- define "persistora.dbCaEnabled" -}}
{{- if or .Values.database.tls.caSecret.name .Values.database.tls.caConfigMap.name }}true{{ end }}
{{- end }}

{{- define "persistora.dbCaVolume" -}}
- name: db-ca
{{- if .Values.database.tls.caSecret.name }}
  secret:
    secretName: {{ .Values.database.tls.caSecret.name | quote }}
    items:
      - key: {{ .Values.database.tls.caSecret.key | default "ca.crt" | quote }}
        path: ca.crt
{{- else }}
  configMap:
    name: {{ .Values.database.tls.caConfigMap.name | quote }}
    items:
      - key: {{ .Values.database.tls.caConfigMap.key | default "ca.crt" | quote }}
        path: ca.crt
{{- end }}
{{- end }}

{{- define "persistora.podSecurityContext" -}}
{{- toYaml .Values.podSecurityContext }}
{{- end }}

{{- define "persistora.containerSecurityContext" -}}
{{- toYaml .Values.securityContext }}
{{- end }}

{{/* Studio: selector labels, image and API upstream. */}}
{{- define "persistora.studioSelectorLabels" -}}
{{ include "persistora.selectorLabels" . }}
app.kubernetes.io/component: studio
{{- end }}

{{- define "persistora.studioImage" -}}
{{- $s := .Values.studio.image -}}
{{- $tag := $s.tag | default .Chart.AppVersion -}}
{{- $repo := $s.repository -}}
{{- if $s.registry }}{{ $repo = printf "%s/%s" $s.registry $s.repository }}{{ end -}}
{{- if $s.digest -}}
{{- printf "%s:%s@%s" $repo $tag $s.digest -}}
{{- else -}}
{{- printf "%s:%s" $repo $tag -}}
{{- end -}}
{{- end }}

{{- define "persistora.studioUpstream" -}}
{{- .Values.studio.apiUpstream | default (printf "http://%s:%v" (include "persistora.fullname" .) .Values.service.port) -}}
{{- end }}
