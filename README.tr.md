# SynaptiQ

Sohbetleriniz, kodunuz ve belgeleriniz için Rust tabanlı, yerel öncelikli yapay zekâ asistanı.

[English](README.md) · [Mimari](ARCHITECTURE.md) · [Testler](TESTING.md) · [Derleme ve sürüm](RELEASE.md)

SynaptiQ, GGUF modellerini Ollama veya ayrı bir sunucu gerektirmeden yerel olarak çalıştırır. Windows masaüstü uygulaması portable CPU, AVX2 ve NVIDIA CUDA çıkarımını, akış ve iptali destekler. Modeller açıkça indirilebilir veya mevcut GGUF dosyaları içe aktarılabilir; model ağırlıkları yükleyiciye dahil değildir.

Genel sohbet ve kod üretiminin yanında belgeleri indeksleyip hibrit arama ve kaynaklarla soru sorabilirsiniz. Full Context, uygun seçili bir belgeyi tokenizer ile bütçe denetimi yaparak bağlama ekleyebilir. Sohbetler, ekler ve çalışma alanları yerel saklanır. Model kurulumu sonrası çevrimdışı çıkarım mümkündür; indirmeler ve OpenAI uyumlu uç noktalar dahil uzak API'ler isteğe bağlıdır. Windows'ta sağlayıcı anahtarları Kimlik Bilgileri Yöneticisi'ni kullanır.

Karmaşık PDF tabloları, transkriptler ve faturalarda eksik çıkarım veya yanlış alan ilişkileri görülebilir. Önemli yanıtları kaynaklarından doğrulayın; Full Context eksiksiz çıkarım veya finansal doğruluk garantisi vermez. Bkz. [TESTING.md](TESTING.md).

## Mimari

```mermaid
flowchart LR
  UI[React ve Tauri masaüstü] --> APP[Rust uygulaması]
  APP --> DOC[Belge işleme]
  DOC --> RAG[Yerel embedding ve hibrit arama]
  APP --> RAG
  APP --> LLM[Çıkarım sağlayıcıları]
  LLM --> CPU[Portable ve AVX2 CPU]
  LLM --> GPU[Yalıtılmış CUDA worker]
  LLM --> API[İsteğe bağlı uzak API]
  APP --> DATA[Yerel çalışma alanları ve sohbetler]
```

Rust çekirdeği Tauri'den bağımsızdır. SDK bağları planlanmıştır; bu sürüme dahil değildir.

## Kurulum ve kullanım

Birincil hedef Windows x64'tür. Tek bir NSIS yükleyicisi planlanmaktadır; henüz sürüm yayımlanmamıştır. CUDA için NVIDIA sürücüsü gerekir, CUDA Toolkit son kullanıcı için gerekli değildir. CPU ile kullanım için GPU gerekmez. Test edilen dizüstünde 16 GB RAM ve 4 GB GTX 1650 vardı; gerçek ihtiyaç model, bağlam ve kullanılabilir belleğe bağlıdır.

Kurulumdan sonra bir GGUF modeli ve belge arama için bir embedding modeli seçin veya açıkça indirin. Dosyaları ekleyip indekslenmelerini bekleyin ve belge veya otomatik modu seçin. Mevcut kanıtları kaynak bağlantılarından inceleyin. Genel sohbet belge araması gerektirmez. İlk indirmeler ağ gerektirir; yerel çıkarım sonrasında çevrimdışı çalışabilir.

## Ölçülen performans

Intel i5-10300H, 16 GB RAM ve GTX 1650 4 GB üzerinde Qwen3-4B-Q4_K_M ile sıcak sağlayıcı ölçümlerinin medyanı:

| İşlem motoru | Üretim | İlk görünür metin |
| --- | ---: | ---: |
| Portable CPU | 0,66 token/sn | 71,10 sn |
| AVX2 CPU | 6,56 token/sn | 2,95 sn |
| CUDA, 37/37 katman | 41,95 token/sn | 0,47 sn |

Sonuçlar donanıma ve iş yüküne bağlıdır; diğer ürünlerle kontrollü karşılaştırma değildir. Yöntem, ölçüm aralıkları, bellek ve iptal için [TESTING.md](TESTING.md).

## Kaynaktan derleme

Geliştirme için Rust 2024, Cargo, Node.js/npm, CMake, C++ ve libclang gerekir. Windows için uyumlu MSVC; CUDA worker için [RELEASE.md](RELEASE.md) içinde belirtilen sabit CUDA 12.8 araç zinciri gerekir. Yalnızca CPU derlemeleri CUDA SDK gerektirmez. Son kullanıcı geliştirme araçlarına ihtiyaç duymaz.

```powershell
cargo check --workspace --locked
cargo test --workspace --locked
cd apps/desktop
npm ci
npm run typecheck
npm test
npm run tauri -- dev
```

Yerel çalışma zamanı hazırlığı, installer derlemesi ve denetimleri için [RELEASE.md](RELEASE.md) dosyasını izleyin.

## Lisanslar

Proje [Apache-2.0](LICENSE) lisanslıdır. Yerel çıkarım bildirimleri [native-inference.txt](apps/desktop/src-tauri/licenses/native-inference.txt) dosyasındadır; NVIDIA bildirimleri CUDA paketiyle sağlanır. Model lisansları ayrıdır ve ayrıca incelenmelidir.
