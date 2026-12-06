{{- define "app.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "app.fullname" -}}
{{- if .Values.fullnameOverride -}}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- $name := default .Chart.Name .Values.nameOverride -}}
{{- if contains $name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}
{{- end -}}

{{- define "app.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
app.kubernetes.io/part-of: {{ include "app.name" . }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
{{- end -}}

{{/* Usage: include "app.selectorLabels" (dict "root" . "component" "server") */}}
{{- define "app.selectorLabels" -}}
app.kubernetes.io/name: {{ include "app.name" .root }}
app.kubernetes.io/instance: {{ .root.Release.Name }}
app.kubernetes.io/component: {{ .component }}
{{- end -}}

{{- define "app.componentLabels" -}}
{{ include "app.labels" .root }}
{{ include "app.selectorLabels" . }}
{{- end -}}

{{- define "app.image" -}}
{{- printf "%s:%s" .image.repository (default .root.Chart.AppVersion .image.tag) -}}
{{- end -}}

{{- define "app.secretName" -}}
{{- default (printf "%s-env" (include "app.fullname" .)) .Values.secrets.existingSecret -}}
{{- end -}}

{{- define "app.hasSecret" -}}
{{- if or .Values.secrets.existingSecret .Values.secrets.values }}true{{ end -}}
{{- end -}}

{{/* Hardened container securityContext shared by all containers. */}}
{{- define "app.containerSecurityContext" -}}
allowPrivilegeEscalation: false
readOnlyRootFilesystem: true
capabilities:
  drop: ["ALL"]
{{- end -}}

{{/* ---- Keto specific ---- */}}

{{- define "app.systemNamespace" -}}
{{- default .Release.Namespace .Values.namespaces.system -}}
{{- end -}}

{{- define "app.workspacesNamespace" -}}
{{- .Values.namespaces.workspaces -}}
{{- end -}}

{{/*
Backend deployment shared by the roles of the single `keto` binary.
Usage: include "app.backendDeployment" (dict "root" . "component" "proxy" "args" (list "proxy") "values" .Values.proxy "ports" (list (dict "name" "stream" "port" 8081)))
*/}}
{{- define "app.backendDeployment" -}}
{{- $root := .root -}}
apiVersion: apps/v1
kind: Deployment
metadata:
  name: {{ include "app.fullname" $root }}-{{ .component }}
  namespace: {{ include "app.systemNamespace" $root }}
  labels:
    {{- include "app.componentLabels" (dict "root" $root "component" .component) | nindent 4 }}
spec:
  replicas: {{ .values.replicas }}
  selector:
    matchLabels:
      {{- include "app.selectorLabels" (dict "root" $root "component" .component) | nindent 6 }}
  template:
    metadata:
      annotations:
        checksum/config: {{ include (print $root.Template.BasePath "/configmap.yaml") $root | sha256sum }}
        checksum/secret: {{ include (print $root.Template.BasePath "/secret.yaml") $root | sha256sum }}
      labels:
        {{- include "app.componentLabels" (dict "root" $root "component" .component) | nindent 8 }}
    spec:
      serviceAccountName: {{ include "app.fullname" $root }}-{{ .component }}
      automountServiceAccountToken: true # talks to the Kubernetes API
      enableServiceLinks: false
      terminationGracePeriodSeconds: 30
      {{- with $root.Values.imagePullSecrets }}
      imagePullSecrets:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      securityContext:
        runAsNonRoot: true
        runAsUser: 65532
        runAsGroup: 65532
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: {{ .component }}
          image: {{ include "app.image" (dict "root" $root "image" $root.Values.image) | quote }}
          imagePullPolicy: {{ $root.Values.image.pullPolicy }}
          args: {{ toJson .args }}
          env:
            - name: KETO_CONFIG
              value: /etc/keto/keto.yaml
            - name: POD_NAME
              valueFrom:
                fieldRef: { fieldPath: metadata.name }
            {{- with $root.Values.extraEnv }}
            {{- toYaml . | nindent 12 }}
            {{- end }}
          {{- if include "app.hasSecret" $root }}
          envFrom:
            - secretRef:
                name: {{ include "app.secretName" $root }}
          {{- end }}
          ports:
            {{- range .ports }}
            - { name: {{ .name }}, containerPort: {{ .port }}, protocol: TCP }
            {{- end }}
            - { name: admin, containerPort: 9090, protocol: TCP }
          startupProbe:
            httpGet: { path: /healthz, port: admin }
            periodSeconds: 2
            failureThreshold: 30
          livenessProbe:
            httpGet: { path: /healthz, port: admin }
            periodSeconds: 15
          readinessProbe:
            httpGet: { path: /readyz, port: admin }
            periodSeconds: 5
          resources:
            {{- toYaml .values.resources | nindent 12 }}
          securityContext:
            {{- include "app.containerSecurityContext" $root | nindent 12 }}
          volumeMounts:
            - { name: config, mountPath: /etc/keto, readOnly: true }
      volumes:
        - name: config
          configMap:
            name: {{ include "app.fullname" $root }}-config
      {{- with .values.nodeSelector }}
      nodeSelector:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      {{- with .values.tolerations }}
      tolerations:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      {{- with .values.affinity }}
      affinity:
        {{- toYaml . | nindent 8 }}
      {{- end }}
{{- end -}}

{{/* Service for a backend role. Usage: include "app.backendService" (dict "root" . "component" "proxy" "ports" (list (dict "name" "stream" "port" 8081))) */}}
{{- define "app.backendService" -}}
apiVersion: v1
kind: Service
metadata:
  name: {{ include "app.fullname" .root }}-{{ .component }}
  namespace: {{ include "app.systemNamespace" .root }}
  labels:
    {{- include "app.componentLabels" (dict "root" .root "component" .component) | nindent 4 }}
spec:
  type: ClusterIP
  selector:
    {{- include "app.selectorLabels" (dict "root" .root "component" .component) | nindent 4 }}
  ports:
    {{- range .ports }}
    - { name: {{ .name }}, port: {{ .port }}, targetPort: {{ .name }}, protocol: TCP }
    {{- end }}
    - { name: admin, port: 9090, targetPort: admin, protocol: TCP }
{{- end -}}
