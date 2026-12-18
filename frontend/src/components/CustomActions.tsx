import { useState } from 'react';
import { AXIOS_INSTANCE } from '@/lib/rust_api/custom-axios';
import { useCameras } from '@/lib/cameras';
import { useQueryClient } from '@tanstack/react-query';
import { 
  Zap, Trash2, Pencil, AlertCircle, CheckCircle2, Play, Plus, Loader2, BookOpen, Pause, Power,
  Clock, ChevronDown, ChevronUp
} from 'lucide-react';
import { Card, CardContent, CardHeader, CardTitle, CardDescription } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';

import { 
  useGetCustomActions,
  getGetCustomActionsQueryKey,
  useAddCustomAction,
  useTestCustomAction,
  useDeleteCustomAction
} from '@/lib/rust_api/schema';
import { getErrorMessage } from '../main';

const TELEGRAM_PHOTO_TEMPLATE = `{
  "chat_id": "-1001234567890",
  "photo": "\${PLATE_CROP}",
  "parse_mode": "HTML",
  "caption": "🚚 <b>\${LICENCE_PLATE}</b>\\nKamera: \${CAMERA_NAME}\\nWaktu: \${TIMESTAMP_LOCAL}"
}`;

type ActionHistoryItem = {
  plate_read_id: number;
  plate: string;
  camera_id?: number | null;
  status?: number | null;
  ok: boolean;
  body: string;
  error?: string | null;
};

function parseProviderError(body?: string | null): string | null {
  if (!body) return null;
  try {
    const parsed = JSON.parse(body);
    if (parsed && typeof parsed === 'object') {
      const code = parsed.error_code ?? parsed.code;
      const description = parsed.description ?? parsed.message ?? parsed.error;
      if (description) {
        return `${code ? `error_code ${code}: ` : ''}${description}`;
      }
    }
  } catch {
    // Bukan JSON; tampilkan body mentah di tempat lain.
  }
  return null;
}

function formatActionTime(value?: string | null): string {
  if (!value) return '';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString('id-ID');
}

export default function CustomActions() {
  const queryClient = useQueryClient();

  const { data: actions, isLoading: isLoadingActions } = useGetCustomActions();
  const addActionMutation = useAddCustomAction();
  const testActionMutation = useTestCustomAction();
  const deleteActionMutation = useDeleteCustomAction();

  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [method, setMethod] = useState('POST');
  const [delaySeconds, setDelaySeconds] = useState<number | ''>(''); // <-- Delay state
  const [kind, setKind] = useState<'webhook' | 'gate'>('webhook');
  const [cameraId, setCameraId] = useState<string>('');
  const { data: cameras } = useCameras();
  const [editingId, setEditingId] = useState<number | null>(null);
  const [showHelp, setShowHelp] = useState(false);
  const [authType, setAuthType] = useState('NONE');
  const [authToken, setAuthToken] = useState('');
  const [authUsername, setAuthUsername] = useState('');
  const [authPassword, setAuthPassword] = useState('');
  
  const [apiKeyName, setApiKeyName] = useState('X-API-Key');
  const [apiKeyValue, setApiKeyValue] = useState('');
  const [apiKeyPlacement, setApiKeyPlacement] = useState<'header' | 'query'>('header');

  const [headersStr, setHeadersStr] = useState('{\n  "Content-Type": "application/json"\n}');
  const [bodyTemplate, setBodyTemplate] = useState('{\n  "plate": "${LICENCE_PLATE}"\n}');

  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<{ status: number; body: string } | null>(null);
  
  const [expandedId, setExpandedId] = useState<number | null>(null); // Track expanded item
  // Hasil "Test" untuk action yang sudah tersimpan (pakai kredensial asli di server)
  const [testingId, setTestingId] = useState<number | null>(null);
  const [togglingId, setTogglingId] = useState<number | null>(null);

  // Jeda / aktifkan satu action (tidak dijalankan sampai aktif lagi)
  const toggleActionEnabled = async (action: { id: number; enabled?: boolean }) => {
    setTogglingId(action.id);
    setError(null);
    try {
      await AXIOS_INSTANCE.post(`/api/custom-actions/${action.id}/enabled`, {
        enabled: action.enabled === false,
      });
      await queryClient.invalidateQueries({ queryKey: getGetCustomActionsQueryKey() });
    } catch (err: any) {
      setError(getErrorMessage(err) || 'Gagal mengubah status action.');
    } finally {
      setTogglingId(null);
    }
  };
  const [rowTest, setRowTest] = useState<{ id: number; ok: boolean; text: string } | null>(null);
  const [testingHistoryId, setTestingHistoryId] = useState<number | null>(null);
  const [historyTest, setHistoryTest] = useState<{
    id: number;
    results: ActionHistoryItem[];
    error?: string;
  } | null>(null);

  const handleTestSavedHistory = async (action: { id: number }) => {
    setTestingHistoryId(action.id);
    setHistoryTest(null);
    try {
      const res = await AXIOS_INSTANCE.post<{ results: ActionHistoryItem[] }>(
        `/api/custom-actions/${action.id}/test-history`,
        { limit: 3 },
      );
      setHistoryTest({ id: action.id, results: res.data.results ?? [] });
      await queryClient.invalidateQueries({ queryKey: getGetCustomActionsQueryKey() });
    } catch (err: any) {
      setHistoryTest({
        id: action.id,
        results: [],
        error: getErrorMessage(err) || 'Gagal menguji history',
      });
    } finally {
      setTestingHistoryId(null);
    }
  };

  const handleTestSaved = async (action: { id: number }) => {
    setTestingId(action.id);
    setRowTest(null);
    try {
      const res = await AXIOS_INSTANCE.post<{ status: number; body: string }>(
        `/api/custom-actions/${action.id}/test`,
      );
      const ok = res.data.status >= 200 && res.data.status < 300;
      const snippet = (res.data.body || '').replace(/\s+/g, ' ').slice(0, 160);
      setRowTest({
        id: action.id,
        ok,
        text: `HTTP ${res.data.status}${snippet ? ` · ${snippet}` : ''}`,
      });
    } catch (err: any) {
      setRowTest({
        id: action.id,
        ok: false,
        text: getErrorMessage(err) || 'Gagal menghubungi server',
      });
    } finally {
      setTestingId(null);
    }
  };

  const buildPayload = () => {
    let headersObj = null;
    if (headersStr.trim()) {
      try {
        headersObj = JSON.parse(headersStr);
      } catch (e) {
        throw new Error("Headers must be valid JSON.");
      }
    }

    let authData = null;
    if (authType === 'BEARER') {
      authData = { token: authToken };
    } else if (authType === 'BASIC') {
      authData = { username: authUsername, password: authPassword };
    } else if (authType === 'API_KEY') {
      authData = { 
        key: apiKeyValue, 
        header_name: apiKeyName.trim() || 'X-API-Key', 
        placement: apiKeyPlacement 
      };
    }

    return {
      name: name.trim() || 'Unnamed Action',
      url,
      method,
      kind,
      camera_id: cameraId ? Number(cameraId) : null,
      delay_seconds: delaySeconds === '' ? 0 : Number(delaySeconds), // <-- Set delay
      auth_type: authType,
      auth_data: authData,
      headers: headersObj,
      body_template: bodyTemplate.trim() || null,
    };
  };

  const handleTest = async () => {
    setError(null);
    setSuccess(null);
    setTestResult(null);

    try {
      if (!url) throw new Error("URL is required");
      const payload = buildPayload();
      
      const res = await testActionMutation.mutateAsync({ data: payload });
      setTestResult({
        status: res.status,
        body: res.body
      });
      setSuccess("Test executed successfully. Check the response below.");
    } catch (err: any) {
      setError(getErrorMessage(err) || "Failed to test action.");
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);
    setTestResult(null);

    try {
      if (!url || !name) throw new Error("Name and URL are required");
      const payload = buildPayload();

      if (editingId === null) {
        await addActionMutation.mutateAsync({ data: payload });
      } else {
        // auth_data null/kosong -> backend mempertahankan kredensial lama
        const editPayload = {
          ...payload,
          auth_data:
            payload.auth_data && Object.keys(payload.auth_data).length > 0
              ? payload.auth_data
              : null,
        };
        await AXIOS_INSTANCE.put(`/api/custom-actions/${editingId}`, editPayload);
      }

      queryClient.invalidateQueries({ queryKey: getGetCustomActionsQueryKey() });
      setSuccess(editingId === null ? "Custom action saved successfully!" : "Action diperbarui.");
      setEditingId(null);

      setName('');
      setUrl('');
      setDelaySeconds('');
      setAuthType('NONE');
      setAuthToken('');
      setAuthUsername('');
      setAuthPassword('');
      setApiKeyValue('');
      setApiKeyName('X-API-Key');
      setApiKeyPlacement('header');
      setCameraId('');
    } catch (err: any) {
      const errorMessage = getErrorMessage(err);
      setError(errorMessage);
    }
  };

  const handleEdit = (action: {
    id: number;
    name: string;
    method: string;
    url: string;
    auth_type: string;
    headers?: unknown;
    body_template?: string | null;
    delay_seconds?: number | null;
    kind?: string;
  }) => {
    setError(null);
    setSuccess(null);
    setTestResult(null);
    setEditingId(action.id);
    setName(action.name);
    setMethod(action.method);
    setUrl(action.url);
    setAuthType(action.auth_type);
    setDelaySeconds(action.delay_seconds ?? '');
    setHeadersStr(action.headers ? JSON.stringify(action.headers, null, 2) : '{}');
    setBodyTemplate(action.body_template ?? '');
    setKind(action.kind === 'gate' ? 'gate' : 'webhook');
    setCameraId(
      (action as { camera_id?: number | null }).camera_id
        ? String((action as { camera_id?: number | null }).camera_id)
        : '',
    );
    // Kredensial tidak pernah ditampilkan -> biarkan kosong = pakai yang lama
    setAuthToken('');
    setAuthUsername('');
    setAuthPassword('');
    setApiKeyValue('');
    window.scrollTo({ top: 0, behavior: 'smooth' });
  };

  const handleDelete = async (id: number) => {
    if (!confirm("Are you sure you want to delete this action?")) return;
    try {
      // @ts-ignore
      await deleteActionMutation.mutateAsync({ id });
      queryClient.invalidateQueries({ queryKey: getGetCustomActionsQueryKey() });
    } catch (err: any) {
      alert("Failed to delete action");
    }
  };

  const applyExample = (example: 'telegram' | 'whatsapp') => {
    setKind('webhook');
    setMethod('POST');
    setHeadersStr('{\n  "Content-Type": "application/json"\n}');
    if (example === 'telegram') {
      setAuthType('NONE');
      // Kalau URL Telegram lama masih /sendMessage, arahkan ke /sendPhoto agar
      // field "photo" dikirim sebagai multipart file.
      setUrl((current) =>
        /api\.telegram\.org\/bot[^/]+\/sendMessage(?:\?|$)/i.test(current)
          ? current.replace(/\/sendMessage(\?|$)/, '/sendPhoto$1')
          : current,
      );
      setBodyTemplate(TELEGRAM_PHOTO_TEMPLATE);
    } else {
      setAuthType('BASIC');
      setBodyTemplate(
        '{\n  "phone": "628123456789@s.whatsapp.net",\n  "message": "Plat ${LICENCE_PLATE} terdeteksi di ${CAMERA_NAME}"\n}',
      );
    }
  };

  const usesPlateCrop = bodyTemplate.includes('${PLATE_CROP}');
  const isTelegramUrl = /api\.telegram\.org\/bot/i.test(url);
  const isTelegramSendMessage = /\/sendMessage(?:\?|$)/.test(url);
  const isTelegramSendPhoto = /\/sendPhoto(?:\?|$)/.test(url);
  const hasTelegramPhotoField = /"photo"\s*:/.test(bodyTemplate);
  const telegramPhotoUrlMismatch = isTelegramUrl && usesPlateCrop && !isTelegramSendPhoto;
  const telegramPhotoFieldMismatch = isTelegramUrl && isTelegramSendPhoto && !hasTelegramPhotoField;

  return (
    <div className="space-y-6">
      {/* Panduan integrasi */}
      <Card>
        <CardHeader>
          <CardTitle
            className="flex items-center gap-2 text-base cursor-pointer select-none"
            onClick={() => setShowHelp(!showHelp)}
          >
            <BookOpen className="w-4 h-4 text-primary" />
            Panduan Webhook (Telegram / WhatsApp)
            <ChevronDown
              className={`ml-auto w-4 h-4 text-muted-foreground transition-transform ${
                showHelp ? 'rotate-180' : ''
              }`}
            />
          </CardTitle>
          {!showHelp && (
            <CardDescription>
              Contoh siap pakai untuk mengirim notifikasi plat ke Telegram bot atau gateway
              WhatsApp (GOWA).
            </CardDescription>
          )}
        </CardHeader>
        {showHelp && (
          <CardContent className="space-y-4 text-sm">
            <div className="rounded-md border p-3 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <p className="font-medium">Telegram Bot</p>
                <Button type="button" variant="outline" size="sm" onClick={() => applyExample('telegram')}>
                  Pakai template
                </Button>
              </div>
              <ul className="list-disc pl-4 text-xs text-muted-foreground space-y-1">
                <li>
                  Target URL: <code className="rounded bg-muted px-1">https://api.telegram.org/bot&lt;TOKEN&gt;/sendPhoto</code>
                </li>
                <li>Authentication Type: <b>None</b> (token sudah di URL)</li>
                <li>
                  <code className="rounded bg-muted px-1">chat_id</code>: chat pribadi (angka) atau grup
                  (<code className="rounded bg-muted px-1">-100…</code>); bisa dilihat lewat{' '}
                  <code className="rounded bg-muted px-1">/getUpdates</code>
                </li>
                <li>
                  Tulis baris baru sebagai <code className="rounded bg-muted px-1">
</code> (escape JSON),
                  bukan enter biasa
                </li>
                <li>
                  Batas Telegram ± 1 pesan/detik per chat, ± 20/menit per grup — naikkan
                  “Jeda sebelum plat yang sama dicatat lagi” bila ramai
                </li>
                <li>
                  <b>Token bot terlihat di URL</b> oleh admin di halaman ini; jangan bagikan dashboard
                  ke non-admin, dan rotate token di @BotFather bila bocor
                </li>
                <li>
                  Untuk mengirim crop plat, gunakan endpoint <code className="rounded bg-muted px-1">/sendPhoto</code>,
                  field <code className="rounded bg-muted px-1">photo</code>, dan variabel{' '}
                  <code className="rounded bg-muted px-1">{'${PLATE_CROP}'}</code> (bukan{' '}
                  <code className="rounded bg-muted px-1">/sendMessage</code> + <code className="rounded bg-muted px-1">text</code>).
                </li>
                <li>
                  Setelah disimpan, tombol <b>Test 3 history</b> mengirim crop asli 3 history terakhir sehingga
                  hasil/error code Telegram bisa dicek langsung di daftar action.
                </li>
              </ul>
              <pre className="overflow-auto rounded-md border bg-muted/40 p-2 font-mono text-[11px]">
                {TELEGRAM_PHOTO_TEMPLATE}
              </pre>
            </div>

            <div className="rounded-md border p-3 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <p className="font-medium">WhatsApp (GOWA / go-whatsapp-web-multidevice)</p>
                <Button type="button" variant="outline" size="sm" onClick={() => applyExample('whatsapp')}>
                  Pakai template
                </Button>
              </div>
              <ul className="list-disc pl-4 text-xs text-muted-foreground space-y-1">
                <li>
                  Target URL: <code className="rounded bg-muted px-1">http://&lt;host&gt;:&lt;port&gt;/send/message</code>
                </li>
                <li>
                  Authentication Type: <b>Basic</b> (username/password sama dengan{' '}
                  <code className="rounded bg-muted px-1">APP_BASIC_AUTH</code> GOWA)
                </li>
                <li>
                  Nomor tujuan format <code className="rounded bg-muted px-1">628xxx@s.whatsapp.net</code>
                </li>
                <li>
                  Untuk gateway di Docker/LAN, pastikan <code className="rounded bg-muted px-1">WEBHOOK_ALLOW_PRIVATE=true</code>{' '}
                  di .env backend
                </li>
              </ul>
            </div>

            <p className="text-xs text-muted-foreground">
              Variabel yang tersedia ada di tabel di bawah <b>Body Template</b>. Action dengan{' '}
              <code>{'${PLATE_CROP}'}</code> mengirim multipart saat ada event kamera dan saat menekan{' '}
              <b>Test 3 history</b> pada action tersimpan. Tombol <b>Test Action</b> di form hanya untuk
              template teks karena tidak memiliki file crop kamera.
            </p>
          </CardContent>
        )}
      </Card>

      {/* Creation / Test Form */}
      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <Zap className="w-5 h-5 text-primary" />
            Create Webhook / Action
          </CardTitle>
          <CardDescription>Configure and test HTTP requests triggered by ANPR events.</CardDescription>
        </CardHeader>
        <CardContent>
          <form className="space-y-4" onSubmit={handleSave}>
            <div className="space-y-2 rounded-md border p-3">
              <Label>Jenis aksi</Label>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <label className={`flex items-start gap-2 rounded-md border p-2 text-sm cursor-pointer ${kind === 'webhook' ? 'border-primary bg-primary/5' : ''}`}>
                  <input
                    type="radio"
                    name="kind"
                    className="mt-0.5 h-4 w-4"
                    checked={kind === 'webhook'}
                    onChange={() => setKind('webhook')}
                  />
                  <span>
                    <span className="font-medium">Kirim notifikasi (webhook)</span>
                    <span className="block text-xs text-muted-foreground">
                      Dipanggil untuk setiap plat terdeteksi. Boleh retry.
                    </span>
                  </span>
                </label>
                <label className={`flex items-start gap-2 rounded-md border p-2 text-sm cursor-pointer ${kind === 'gate' ? 'border-primary bg-primary/5' : ''}`}>
                  <input
                    type="radio"
                    name="kind"
                    className="mt-0.5 h-4 w-4"
                    checked={kind === 'gate'}
                    onChange={() => setKind('gate')}
                  />
                  <span>
                    <span className="font-medium">Buka gerbang (kritis)</span>
                    <span className="block text-xs text-muted-foreground">
                      Hanya plat di daftar izin, dikirim sekali tanpa retry.
                    </span>
                  </span>
                </label>
              </div>
            </div>
            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
              <div className="space-y-2">
                <Label>Action Name</Label>
                <Input value={name} onChange={e => setName(e.target.value)} placeholder="e.g. Open Gate 1" required />
              </div>
              <div className="space-y-2">
                <Label>HTTP Method</Label>
                <select 
                  value={method} 
                  onChange={e => setMethod(e.target.value)}
                  className="flex h-10 w-full items-center justify-between rounded-md border border-input bg-background px-3 py-2 text-sm ring-offset-background placeholder:text-muted-foreground focus:outline-none focus:ring-2 focus:ring-ring focus:ring-offset-2"
                >
                  <option value="GET">GET</option>
                  <option value="POST">POST</option>
                  <option value="PUT">PUT</option>
                  <option value="DELETE">DELETE</option>
                </select>
              </div>
              {/* Delay Section */}
              <div className="space-y-2">
                <Label>Delay (Seconds)</Label>
                <Input 
                  type="number" 
                  min="0"
                  value={delaySeconds} 
                  onChange={e => setDelaySeconds(e.target.value === '' ? '' : Number(e.target.value))} 
                  placeholder="0 (immediate)" 
                />
              </div>
            </div>

            <div className="space-y-2">
              <Label>Berlaku untuk kamera</Label>
              <select
                value={cameraId}
                onChange={e => setCameraId(e.target.value)}
                className="flex h-10 w-full items-center justify-between rounded-md border border-input bg-background px-3 py-2 text-sm"
              >
                <option value="">Semua kamera</option>
                {(cameras ?? []).map((cam: { id: number; name: string }) => (
                  <option key={cam.id} value={String(cam.id)}>
                    {cam.name}
                  </option>
                ))}
              </select>
              <p className="text-xs text-muted-foreground">
                Pilih satu kamera bila action ini hanya untuk titik tersebut (mis. webhook
                khusus kamera masuk).
              </p>
            </div>
            <div className="space-y-2">
              <Label>Target URL</Label>
              <Input value={url} onChange={e => setUrl(e.target.value)} placeholder="https://api.example.com/webhook" required type="url" />
            </div>

            {/* Auth Section */}
            <div className="space-y-4 p-4 border rounded-lg bg-muted/20">
              <div className="space-y-2">
                <Label>Authentication Type</Label>
                <select 
                  value={authType} 
                  onChange={e => setAuthType(e.target.value)}
                  className="flex h-10 w-full rounded-md border border-input bg-background px-3 py-2 text-sm"
                >
                  <option value="NONE">None</option>
                  <option value="BEARER">Bearer Token</option>
                  <option value="BASIC">Basic Auth</option>
                  <option value="API_KEY">API Key</option>
                </select>
              </div>

              {authType === 'BEARER' && (
                <div className="space-y-2">
                  <Label>Token</Label>
                  <Input value={authToken} onChange={e => setAuthToken(e.target.value)} placeholder="eyJh..." />
                </div>
              )}

              {authType === 'BASIC' && (
                <div className="grid grid-cols-2 gap-4">
                  <div className="space-y-2">
                    <Label>Username</Label>
                    <Input value={authUsername} onChange={e => setAuthUsername(e.target.value)} />
                  </div>
                  <div className="space-y-2">
                    <Label>Password</Label>
                    <Input type="password" value={authPassword} onChange={e => setAuthPassword(e.target.value)} />
                  </div>
                </div>
              )}

              {authType === 'API_KEY' && (
                <div className="space-y-3">
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                    <div className="space-y-2">
                      <Label>Placement</Label>
                      <select
                        value={apiKeyPlacement}
                        onChange={e => setApiKeyPlacement(e.target.value as 'header' | 'query')}
                        className="flex h-10 w-full rounded-md border border-input bg-background px-3 py-2 text-sm"
                      >
                        <option value="header">Header</option>
                        <option value="query">URL Query Parameter</option>
                      </select>
                    </div>
                    <div className="space-y-2 sm:col-span-2">
                      <Label>{apiKeyPlacement === 'header' ? 'Header Name' : 'Query Parameter Name'}</Label>
                      <Input 
                        value={apiKeyName} 
                        onChange={e => setApiKeyName(e.target.value)} 
                        placeholder={apiKeyPlacement === 'header' ? 'X-API-Key' : 'api_key'} 
                      />
                    </div>
                  </div>
                  <div className="space-y-2">
                    <Label>Key Value</Label>
                    <Input 
                      type="password" 
                      value={apiKeyValue} 
                      onChange={e => setApiKeyValue(e.target.value)} 
                      placeholder="e.g. secret_123456789" 
                    />
                  </div>
                </div>
              )}
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <div className="space-y-2">
                <Label>Headers (JSON)</Label>
                <textarea
                  value={headersStr}
                  onChange={e => setHeadersStr(e.target.value)}
                  className="flex min-h-[120px] w-full rounded-md border border-input bg-background px-3 py-2 text-sm font-mono"
                  placeholder='{"Content-Type": "application/json"}'
                />
              </div>
              <div className="space-y-2">
                <Label>Body Template</Label>
                <textarea
                  value={bodyTemplate}
                  onChange={e => setBodyTemplate(e.target.value)}
                  className="flex min-h-[120px] w-full rounded-md border border-input bg-background px-3 py-2 text-sm font-mono"
                  placeholder='{"plate": "${LICENCE_PLATE}"}'
                />
                <div className="overflow-hidden rounded-md border">
                  <table className="w-full text-xs">
                    <thead className="bg-muted/50 text-muted-foreground">
                      <tr>
                        <th className="px-2 py-1.5 text-left font-medium">Variabel</th>
                        <th className="px-2 py-1.5 text-left font-medium">Isi</th>
                        <th className="px-2 py-1.5 text-left font-medium">Contoh</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y">
                      {[
                        ['${LICENCE_PLATE}', 'plat nomor (bentuk baku)', 'W3007CH'],
                        ['${CAMERA_ID}', 'id kamera', '4'],
                        ['${CAMERA_NAME}', 'nama / lokasi kamera', 'TS3 MASUK'],
                        ['${TIMESTAMP}', 'waktu kejadian (UTC, RFC3339)', '2026-12-15T00:33:54Z'],
                        ['${TIMESTAMP_LOCAL}', 'waktu lokal, mudah dibaca', '15 Des 2026 07.33 WIB'],
                        ['${CONFIDENCE}', 'tingkat keyakinan (0–1)', '0.97'],
                        ['${PLATE_CROP}', 'file crop plat (multipart; Telegram pakai field photo)', 'W3007CH_123_crop.webp'],
                      ].map(([code, desc, example]) => (
                        <tr key={code}>
                          <td className="px-2 py-1.5 whitespace-nowrap">
                            <code className="rounded bg-muted px-1 py-0.5 font-mono">{code}</code>
                          </td>
                          <td className="px-2 py-1.5 text-muted-foreground">{desc}</td>
                          <td className="px-2 py-1.5">
                            <code className="rounded bg-muted px-1 py-0.5 font-mono text-[11px]">
                              {example}
                            </code>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </div>
            </div>

            {telegramPhotoUrlMismatch && (
              <div className="flex flex-col sm:flex-row sm:items-center gap-3 rounded-md border border-amber-500/40 bg-amber-500/10 p-3 text-sm text-amber-700 dark:text-amber-400">
                <div className="flex items-start gap-2">
                  <AlertCircle className="w-4 h-4 shrink-0 mt-0.5" />
                  <p>
                    Template memakai <code>{'${PLATE_CROP}'}</code>, tetapi URL Telegram masih{' '}
                    <code>/sendMessage</code>. Telegram hanya menerima file foto lewat{' '}
                    <code>/sendPhoto</code> dengan field{' '}
                    <code>{'"photo": "${PLATE_CROP}"'}</code>.
                  </p>
                </div>
                {isTelegramSendMessage && (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="shrink-0"
                    onClick={() => setUrl(url.replace(/\/sendMessage(\?|$)/, '/sendPhoto$1'))}
                  >
                    Ganti ke sendPhoto
                  </Button>
                )}
              </div>
            )}
            {telegramPhotoFieldMismatch && (
              <div className="flex items-start gap-2 rounded-md border border-amber-500/40 bg-amber-500/10 p-3 text-sm text-amber-700 dark:text-amber-400">
                <AlertCircle className="w-4 h-4 shrink-0 mt-0.5" />
                <p>
                  URL sudah <code>/sendPhoto</code>, tetapi Body Template belum memiliki field{' '}
                  <code>"photo"</code>. Tambahkan{' '}
                  <code>{'"photo": "${PLATE_CROP}"'}</code> agar file crop dikirim sebagai foto.
                </p>
              </div>
            )}

            {/* Status Messages */}
            {error && (
              <div className="flex items-center gap-2 text-sm text-destructive bg-destructive/10 p-3 rounded-md">
                <AlertCircle className="w-4 h-4 shrink-0" />
                <p>{error}</p>
              </div>
            )}
            {success && (
              <div className="flex items-center gap-2 text-sm text-green-600 bg-green-50 p-3 rounded-md">
                <CheckCircle2 className="w-4 h-4 shrink-0" />
                <p>{success}</p>
              </div>
            )}
            {testResult && (
              <div className="mt-4 p-4 border rounded-md bg-muted/30">
                <div className="flex items-center gap-2 mb-2">
                  <Badge variant={testResult.status < 300 ? "default" : "destructive"}>
                    HTTP {testResult.status}
                  </Badge>
                  <span className="text-sm font-medium">Response Body:</span>
                </div>
                <pre className="text-xs p-2 bg-background border rounded overflow-auto max-h-40">
                  {testResult.body || "(Empty Response)"}
                </pre>
              </div>
            )}

            {/* Actions */}
            <div className="flex items-center gap-3 pt-4 border-t">
              <Button type="button" variant="secondary" onClick={handleTest} disabled={testActionMutation.isPending}>
                {testActionMutation.isPending ? <Loader2 className="w-4 h-4 mr-2 animate-spin" /> : <Play className="w-4 h-4 mr-2" />}
                Test Action
              </Button>
              <Button type="submit" disabled={addActionMutation.isPending}>
                {addActionMutation.isPending ? <Loader2 className="w-4 h-4 mr-2 animate-spin" /> : <Plus className="w-4 h-4 mr-2" />}
                {editingId === null ? 'Save Action' : 'Save Changes'}
              </Button>
              {editingId !== null && (
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() => {
                    setEditingId(null);
                    setName('');
                    setUrl('');
                    setBodyTemplate('');
                    setHeadersStr('{\n  "Content-Type": "application/json"\n}');
                    setAuthType('NONE');
                    setAuthToken('');
                    setAuthUsername('');
                    setAuthPassword('');
                    setApiKeyValue('');
                    setKind('webhook');
                    setCameraId('');
                  }}
                >
                  Cancel
                </Button>
              )}
            </div>
          </form>
        </CardContent>
      </Card>

      {/* Existing Actions List */}
      <Card>
        <CardHeader>
          <CardTitle>Saved Actions</CardTitle>
          <CardDescription>Manage active webhooks and hooks.</CardDescription>
        </CardHeader>
        <CardContent>
          {isLoadingActions ? (
            <div className="flex items-center justify-center p-6 text-muted-foreground">
              <Loader2 className="w-6 h-6 animate-spin mr-2" />
              Loading actions...
            </div>
          ) : !actions || actions.length === 0 ? (
            <div className="text-center p-6 text-sm text-muted-foreground border rounded-lg border-dashed">
              No custom actions configured yet.
            </div>
          ) : (
            <div className="space-y-3">
              {actions.map((action: any) => (
                <div
                  key={action.id}
                  className={`flex flex-col p-4 border rounded-lg bg-card gap-2 transition-all ${
                    action.enabled === false ? 'opacity-60' : ''
                  }`}
                >
                  <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
                    <div 
                      className="space-y-1 overflow-hidden cursor-pointer flex-1"
                      onClick={() => setExpandedId(expandedId === action.id ? null : action.id)}
                    >
                      <h4 className="font-semibold text-sm flex items-center gap-2">
                        {action.name}
                        <span
                          className={`text-xs px-2 py-0.5 rounded font-normal ${
                            (action as { kind?: string }).kind === 'gate'
                              ? 'bg-red-500/10 text-red-600'
                              : 'bg-emerald-500/10 text-emerald-600'
                          }`}
                        >
                          {(action as { kind?: string }).kind === 'gate' ? 'gerbang' : 'webhook'}
                        </span>
                        {(action as { camera_id?: number | null }).camera_id ? (
                          <span className="text-xs px-2 py-0.5 rounded bg-sky-500/10 text-sky-600 dark:text-sky-400 font-normal">
                            {cameras?.find(
                              (c: { id: number; name: string }) =>
                                c.id === (action as { camera_id?: number | null }).camera_id,
                            )?.name ?? `kamera ${(action as { camera_id?: number | null }).camera_id}`}
                          </span>
                        ) : (
                          <span className="text-xs px-2 py-0.5 rounded bg-muted text-muted-foreground font-normal">
                            semua kamera
                          </span>
                        )}
                        <span className="text-xs px-2 py-0.5 rounded bg-primary/10 text-primary font-mono font-normal">
                          {action.method}
                        </span>
                        {action.enabled === false && (
                          <span className="text-xs px-2 py-0.5 rounded bg-amber-500/15 text-amber-600 dark:text-amber-400 font-normal">
                            dijeda
                          </span>
                        )}
                        {/* Show configured delay visually */}
                        {action.delay_seconds > 0 && (
                          <span className="flex items-center gap-1 text-xs px-2 py-0.5 rounded bg-amber-500/10 text-amber-600 font-mono font-normal">
                            <Clock className="w-3 h-3" />
                            {action.delay_seconds}s delay
                          </span>
                        )}
                      </h4>
                      <p className="text-xs text-muted-foreground truncate" title={action.url}>
                        {action.url}
                      </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-2 shrink-0">
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0"
                        disabled={togglingId === action.id}
                        title={
                          action.enabled === false
                            ? 'Aktifkan lagi: action akan dijalankan saat ada event'
                            : 'Jeda: action tidak dijalankan sampai diaktifkan lagi'
                        }
                        onClick={() => toggleActionEnabled(action)}
                      >
                        {action.enabled === false ? (
                          <Power className="w-4 h-4 sm:mr-1" />
                        ) : (
                          <Pause className="w-4 h-4 sm:mr-1" />
                        )}
                        <span className="hidden sm:inline">{action.enabled === false ? 'Aktifkan' : 'Jeda'}</span>
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0"
                        title="Kirim permintaan uji dengan plat contoh TEST_PLATE_123"
                        disabled={testingId === action.id}
                        onClick={() => handleTestSaved(action)}
                      >
                        {testingId === action.id ? (
                          <Loader2 className="w-4 h-4 animate-spin sm:mr-1" />
                        ) : (
                          <Play className="w-4 h-4 sm:mr-1" />
                        )}
                        <span className="hidden sm:inline">Test</span>
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0"
                        title="Kirim crop asli dari 3 history terakhir"
                        disabled={testingHistoryId === action.id}
                        onClick={() => handleTestSavedHistory(action)}
                      >
                        {testingHistoryId === action.id ? (
                          <Loader2 className="w-4 h-4 animate-spin sm:mr-1" />
                        ) : (
                          <Play className="w-4 h-4 sm:mr-1" />
                        )}
                        <span className="hidden sm:inline">Test 3 history</span>
                      </Button>
                      <Button 
                        variant="outline" 
                        size="sm"
                        onClick={() => setExpandedId(expandedId === action.id ? null : action.id)}
                        className="shrink-0"
                      >
                        {expandedId === action.id ? <ChevronUp className="w-4 h-4 sm:mr-1" /> : <ChevronDown className="w-4 h-4 sm:mr-1" />}
                        <span className="hidden sm:inline">{expandedId === action.id ? 'Hide' : 'Details'}</span>
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        className="shrink-0"
                        onClick={() => handleEdit(action)}
                      >
                        <Pencil className="w-4 h-4 sm:mr-1" />
                        <span className="hidden sm:inline">Edit</span>
                      </Button>
                      <Button
                        variant="outline"
                        size="sm"
                        className="text-destructive border-destructive/40 hover:bg-destructive/10 shrink-0"
                        onClick={() => handleDelete(action.id)}
                        disabled={deleteActionMutation.isPending}
                      >
                        <Trash2 className="w-4 h-4 sm:mr-1" />
                        <span className="hidden sm:inline">Delete</span>
                      </Button>
                    </div>
                  </div>

                  {rowTest && rowTest.id === action.id && (
                    <p
                      className={`rounded-md border px-2 py-1 text-xs break-all ${
                        rowTest.ok
                          ? 'border-emerald-500/40 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400'
                          : 'border-red-500/40 bg-red-500/10 text-red-600 dark:text-red-400'
                      }`}
                    >
                      {rowTest.ok ? '✓ Terkirim' : '✗ Gagal'} — {rowTest.text}
                    </p>
                  )}

                  {/api\.telegram\.org\/bot/i.test(action.url) &&
                    (!/\/sendPhoto(?:\?|$)/.test(action.url) ||
                      !`${action.body_template ?? ''}`.includes('${PLATE_CROP}')) && (
                      <p className="rounded-md border border-amber-500/40 bg-amber-500/10 px-2 py-1.5 text-xs text-amber-700 dark:text-amber-400">
                        Action Telegram ini belum dikonfigurasi untuk foto: gunakan URL{' '}
                        <code>/sendPhoto</code> dan field{' '}
                        <code>{'"photo": "${PLATE_CROP}"'}</code>. Klik <b>Edit</b> lalu{' '}
                        <b>Pakai template</b> Telegram.
                      </p>
                    )}

                  {action.last_run_at && (
                    <div
                      className={`rounded-md border px-2 py-1.5 text-xs space-y-1 ${
                        action.last_ok === true || action.last_ok === 1
                          ? 'border-emerald-500/40 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400'
                          : 'border-red-500/40 bg-red-500/10 text-red-600 dark:text-red-400'
                      }`}
                    >
                      <div className="font-medium">
                        {action.last_ok === true || action.last_ok === 1
                          ? '✓ Terakhir berhasil'
                          : '✗ Terakhir gagal'}
                        {action.last_status ? ` · HTTP ${action.last_status}` : ''}
                        {action.last_run_at ? ` · ${formatActionTime(action.last_run_at)}` : ''}
                      </div>
                      {action.last_error && <div className="break-words">{action.last_error}</div>}
                      {parseProviderError(action.last_response) && (
                        <div className="break-words">{parseProviderError(action.last_response)}</div>
                      )}
                      {action.last_response && (
                        <pre className="max-h-32 overflow-auto whitespace-pre-wrap break-words rounded bg-background/60 p-1.5 font-mono text-[11px]">
                          {action.last_response}
                        </pre>
                      )}
                    </div>
                  )}

                  {historyTest && historyTest.id === action.id && (
                    <div className="rounded-md border bg-muted/30 p-2.5 text-xs space-y-2">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-medium">Test 3 history terakhir</span>
                        {historyTest.error && (
                          <span className="text-destructive break-words">{historyTest.error}</span>
                        )}
                      </div>
                      {historyTest.results.length === 0 && !historyTest.error && (
                        <p className="text-muted-foreground">Tidak ada hasil.</p>
                      )}
                      {historyTest.results.map((item) => (
                        <div
                          key={item.plate_read_id}
                          className={`rounded-md border p-2 space-y-1 ${
                            item.ok
                              ? 'border-emerald-500/40 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400'
                              : 'border-red-500/40 bg-red-500/10 text-red-600 dark:text-red-400'
                          }`}
                        >
                          <div className="font-medium break-words">
                            {item.ok ? '✓' : '✗'} {item.plate}
                            {item.status ? ` · HTTP ${item.status}` : ''}
                            {item.camera_id ? ` · kamera ${item.camera_id}` : ''}
                          </div>
                          {item.error && <div className="break-words">{item.error}</div>}
                          {parseProviderError(item.body) && (
                            <div className="break-words">{parseProviderError(item.body)}</div>
                          )}
                          {item.body && (
                            <pre className="max-h-24 overflow-auto whitespace-pre-wrap break-words rounded bg-background/60 p-1.5 font-mono text-[11px]">
                              {item.body}
                            </pre>
                          )}
                        </div>
                      ))}
                    </div>
                  )}

                  {expandedId === action.id && (
                    <div className="mt-3 pt-3 border-t space-y-3 text-sm animate-in fade-in slide-in-from-top-2">
                      <div>
                        <span className="font-medium text-muted-foreground block mb-1">Authentication</span>
                        <Badge variant="secondary">{action.auth_type}</Badge>
                      </div>

                      {action.headers && Object.keys(action.headers).length > 0 && (
                        <div>
                          <span className="font-medium text-muted-foreground block mb-1">Headers</span>
                          <pre className="p-2 bg-muted rounded-md text-xs overflow-auto max-h-40 font-mono">
                            {JSON.stringify(action.headers, null, 2)}
                          </pre>
                        </div>
                      )}

                      {action.body_template && (
                        <div>
                          <span className="font-medium text-muted-foreground block mb-1">Body Template</span>
                          <pre className="p-2 bg-muted rounded-md text-xs overflow-auto max-h-40 font-mono">
                            {action.body_template}
                          </pre>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  );
}

function Badge({ children, variant, className }: any) {
  const base = "inline-flex items-center rounded-full border px-2.5 py-0.5 text-xs font-semibold transition-colors focus:outline-none focus:ring-2 focus:ring-ring focus:ring-offset-2";
  const variants: any = {
    default: "border-transparent bg-primary text-primary-foreground hover:bg-primary/80",
    destructive: "border-transparent bg-destructive text-destructive-foreground hover:bg-destructive/80",
    secondary: "border-transparent bg-secondary text-secondary-foreground hover:bg-secondary/80", // Added secondary variant
  };
  return (
    <div className={`${base} ${variants[variant] || variants.default} ${className || ''}`}>
      {children}
    </div>
  );
}
