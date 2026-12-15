<div align="center">

<img src="apps/desktop/src-tauri/icons/128x128.png" alt="SynaptiQ logosu" width="96"/>

# SynaptiQ

**Kendi cihazınızda çalışan kişisel yapay zekânız.**

Rust tabanlı, yerel öncelikli yapay zekâ asistanı — sohbet, kod ve belgeler tek bir masaüstü uygulamasında.

[Kurulum](#kurulum) · [Özellikler](#öne-çıkan-özellikler) · [Kullanım rehberi](#kullanım-rehberi) · [Performans](#performans) · [SDK vizyonu](#sdk-vizyonu) · [English](README.en.md)

[![Rust](https://img.shields.io/badge/Rust-2024-orange)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB)](https://tauri.app/)
[![CI](https://github.com/AhmetKanyilmaz/SynaptiQ/actions/workflows/ci.yml/badge.svg)](https://github.com/AhmetKanyilmaz/SynaptiQ/actions/workflows/ci.yml)
[![Lisans](https://img.shields.io/badge/Lisans-Apache%202.0-218B82)](LICENSE)

<br/>

[![Windows x64 ZIP indir](https://img.shields.io/badge/Windows%20x64%20v0.1.0-ZIP%20indir-218B82?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/download/v0.1.0/SynaptiQ-v0.1.0-Windows-x64.zip)

[v0.1.0 sürüm notları](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/tag/v0.1.0) · 519 MiB

</div>

![SynaptiQ karşılama ekranı: belge ekle, kod yaz, öğren ve verileri incele](docs/screenshots/welcome.webp)

## SynaptiQ nedir?

SynaptiQ, büyük dil modellerini kendi bilgisayarınızda çalıştırmanıza ve belgelerinizle doğal dilde konuşmanıza olanak sağlayan açık kaynaklı bir masaüstü uygulamasıdır. Rust ile geliştirilen yapay zekâ çekirdeği; yerel model çıkarımını, belge işleme, arama ve kaynak gösterme özellikleriyle bir araya getirir.

Ollama veya ayrı bir sunucu kurmanız gerekmez. İsterseniz doğrudan bir GGUF modeliyle çevrimdışı çalışabilir, isterseniz kendi API anahtarınızı kullanarak uzak bir yapay zekâ sağlayıcısına bağlanabilirsiniz.

## Öne çıkan özellikler

| Özellik | Açıklama |
| --- | --- |
| **Yerel yapay zekâ** | GGUF modellerini yerel llama.cpp motoruyla çalıştırma, akışlı yanıtlar ve üretimi durdurma. |
| **GPU hızlandırma** | NVIDIA CUDA, AVX2 ve taşınabilir CPU motorları; otomatik motor seçimi ve CPU'ya kontrollü geri dönüş. |
| **Belge ile sohbet (RAG)** | PDF, DOCX, TXT ve Markdown belgelerini indeksleme; anlamsal arama, BM25 ve kaynak atıfları. |
| **Tam bağlam (Full Context)** | Bağlam bütçesine sığan seçili belgeleri bütün olarak modele sunma. |
| **Genel sohbet ve kod** | Belge gerektirmeyen sohbet, çok turlu konuşmalar, Markdown tabloları ve renklendirilmiş kod blokları. |
| **Model yönetimi** | Model indirme ve mevcut GGUF dosyalarını içe aktarma; E5 ve BGE-M3 gömme modeli seçenekleri. |
| **Donanıma duyarlı ayarlar** | RAM, CPU ve GPU bilgileri, performans profilleri, GPU katmanları ve anlık çıkarım metrikleri. |
| **Yerel veri ve isteğe bağlı API** | Yerel sohbet geçmişi ve belge kütüphanesi; açık onayla OpenAI uyumlu sağlayıcı veya Ollama kullanımı. |
| **Türkçe ve İngilizce** | İki dilde arayüz, açık ve koyu tema. |

## Kurulum

### Windows x64

**[SynaptiQ v0.1.0 Windows x64 ZIP dosyasını indir](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/download/v0.1.0/SynaptiQ-v0.1.0-Windows-x64.zip)** (519 MiB)

[Sürüm notları](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/tag/v0.1.0) · [SHA-256 doğrulama dosyası](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/download/v0.1.0/SHA256SUMS.txt) · [Tüm sürümler](https://github.com/AhmetKanyilmaz/SynaptiQ/releases)

1. ZIP arşivini açın ve içindeki `-setup.exe` dosyasını çalıştırın.
2. SynaptiQ'yu açıp **Modeller** ekranından bir model indirin veya bilgisayarınızdaki GGUF dosyasını seçin.
3. **Yeni sohbet** ile başlayın. Belge araması kullanacaksanız ayrıca bir gömme modeli indirin.

**Son kullanıcı için Rust, Node.js, Python, Ollama veya CUDA Toolkit kurulumu gerekmez.** NVIDIA CUDA kullanımı için uyumlu bir NVIDIA sürücüsü yeterlidir; GPU olmadan da CPU motoruyla çalışabilirsiniz. Model ağırlıkları kurulum paketine dahil değildir. İlk model indirmeleri internet bağlantısı gerektirir; yerel model kurulumu sonrasında çevrimdışı kullanım mümkündür.

## Kullanım rehberi

### 1. Genel sohbet ve kod üretimi

Sol üstteki **Yeni sohbet** düğmesiyle bir konuşma açın. Sohbet başlığından model seçebilir, mesaj alanından soru sorabilir veya bir programlama örneği ürettirebilirsiniz. **Otomatik** mod, genel sohbet ve belge sorguları arasında uygun yolu seçer; genel sohbet için belge eklemek gerekmez.

![Qwen3 4B ile yerel İngilizce sohbet ve CUDA hız göstergesi](docs/screenshots/local-chat.webp)

*Gerçek uygulamada Qwen3 4B ile yapılan bir sohbet: CUDA üretim göstergesinde 45,16 token/sn ölçülmüş tekil yanıt.*

### 2. Belgeleri ekleyin ve yönetin

Sol menüden **Belgeler** bölümüne girin. **Belge ekle** düğmesiyle PDF, DOCX, TXT veya Markdown dosyalarını içe aktarın. İndekslenen belgeler kütüphanede görünür; arayabilir, yeniden indeksleyebilir veya silebilirsiniz.

![SynaptiQ belge kütüphanesi ve indekslenmiş PDF dosyaları](docs/screenshots/document-library.webp)

### 3. Belgelerinizle konuşun ve kaynakları inceleyin

Yeni bir sohbette dosya ekleyin veya **Kitaplıktan belge seç** menüsünden ilgili belgeyi seçin. Belge içeriğiyle ilgili bir soru sorun. Yanıttaki `[S1]` gibi kaynak işaretleri ve sağdaki **Kaynaklar** paneli ilgili belge parçalarını ve sayfa bilgilerini incelemeyi sağlar.

![PDF belgesinden soruya yanıt ve sayfa kaynaklı atıf](docs/screenshots/document-citations.webp)

Satış faturaları gibi iş belgeleri üzerinde de soru sorabilir, yanıtta kullanılan sayfa kaynaklarını inceleyebilirsiniz. Aşağıdaki örnek yalnızca yüklenen fatura belgesindeki KDV oranını sorgular.

![Fatura PDF sorgusu ve üç ayrı kaynak kartı](docs/screenshots/invoice-citations.webp)

### 4. Yerel model ve çalışma motoru seçin

**Ayarlar → Yapay zekâ modelleri** bölümünde **Cihaz içi model (GGUF)** sağlayıcısını seçin. Mevcut model dosyanızı açın veya model kütüphanesinden bir model indirin. Çalıştırma motoru olarak Otomatik, CPU portable, CPU AVX2 veya NVIDIA CUDA seçeneklerini kullanabilirsiniz. İsteğe bağlı GPU katmanı, CPU iş parçacığı ve bağlam ayarlarını düzenleyip ayarları kaydedin.

![Yerel GGUF modeli ve NVIDIA CUDA çalışma motoru ayarları](docs/screenshots/model-settings.webp)

Uzak bir API kullanmak isterseniz sağlayıcı ayarlarından uyumlu uç nokta, model adı ve kendi API anahtarınızı tanımlayabilirsiniz.

### 5. Donanımınıza göre optimize edin

**Ayarlar → Performans** bölümünden algılanan CPU, RAM, GPU ve disk bilgilerini inceleyin. Ekonomik, Dengeli, Performans veya Özel profili seçerek donanımınıza uygun ayarları uygulayın.

![Donanım algılama ve dört performans profili](docs/screenshots/performance.webp)

### 6. Belge aramasını yapılandırın

**Ayarlar → Belge işleme** bölümünden gömme modelini ve getirilecek kaynak sayısını (top-k) düzenleyin. Gömme modeli, belgeleri sayısal temsillere dönüştürerek sorunuzla anlam bakımından ilgili içeriklerin bulunmasını sağlar.

![BGE-M3 gömme modeli ve top-k ayarı](docs/screenshots/embeddings.webp)

## Performans

SynaptiQ'nun yerel çıkarım motoru, Intel Core i5-10300H, 16 GB RAM ve NVIDIA GTX 1650 (4 GB VRAM) bulunan bir Windows dizüstü bilgisayarda test edildi.

Qwen3 Q4_K_M modelleriyle 200 tokenlık üretim testlerinde, her yapılandırma için beş sıcak koşunun medyanı:

| Model | Portable CPU | AVX2 CPU | Tam NVIDIA CUDA |
| --- | ---: | ---: | ---: |
| Qwen3 0.6B | 3,75 token/sn | 33,36 token/sn | **136,40 token/sn** |
| Qwen3 4B | 0,66 token/sn | 6,56 token/sn | **41,95 token/sn** |

Qwen3 4B'nin 37/37 katmanı GPU üzerinde çalıştırıldığında toplam ölçülen tepe VRAM **3068 MiB**, sıcak ilk görünür metin süresi medyanı **474 ms** oldu. Aynı testte AVX2'ye kıyasla yaklaşık **6,4 kat** üretim hızı elde edildi.

Sonuçlar belirtilen donanım, model ve test koşullarına aittir. Ayrıntılı yöntem ve ölçümler: [TESTING.md](TESTING.md).

## Teknik mimari

```mermaid
flowchart LR
    UI["React + TypeScript / Tauri 2"] --> CORE["Rust uygulama çekirdeği"]
    CORE --> DOC["Belge işleme"]
    DOC --> EMB["FastEmbed / ONNX"]
    EMB --> DB["SQLite + FTS5"]
    CORE --> SEARCH["BM25 + kosinüs / RRF"]
    DB --> SEARCH
    SEARCH --> CTX["Bağlam ve kaynaklar"]
    CTX --> LLM["Yerel çıkarım / llama.cpp"]
    CORE --> LLM
    LLM --> CPU["Portable / AVX2"]
    LLM --> GPU["NVIDIA CUDA"]
    CORE --> API["İsteğe bağlı uzak API"]
```

| Katman | Teknoloji |
| --- | --- |
| Çekirdek ve eşzamanlılık | Rust, Tokio |
| Masaüstü | Tauri 2, React, TypeScript |
| Yerel model çıkarımı | llama.cpp, GGUF, CPU/AVX2/CUDA |
| Belge indeksleme | FastEmbed, ONNX Runtime, multilingual E5, BGE-M3 |
| Arama ve veri | SQLite, FTS5, BM25, vektör benzerliği, Reciprocal Rank Fusion |
| Dağıtım | GitHub Actions, NSIS, Windows x64 |

Ayrıntılar: [ARCHITECTURE.md](ARCHITECTURE.md).

## SDK vizyonu

SynaptiQ yalnızca bir masaüstü asistanı olarak değil, farklı uygulamalara gömülebilen bir **yerel yapay zekâ motoru** olma hedefiyle geliştiriliyor. Rust çekirdeği masaüstü arayüzünden bağımsızdır; bu mimari gelecekte geliştiricilerin kendi uygulamalarına aynı yetenekleri taşıyabilmesi için temel oluşturuyor.

Planlanan geliştirmeler:

- Belge işleme, gömme, arama ve çıkarım bileşenlerini sunan kararlı bir **Rust SDK**.
- Android (Kotlin) ve iOS (Swift) uygulamalarına ARM64 üzerinde yerel yapay zekâ entegrasyonu.
- C ABI üzerinden Dart/Flutter ve C# gibi farklı uygulama ekosistemleri için bağlantılar.
- Mobil ve gömülü cihazlara uygun model yönetimi, bellek bütçeleri ve çalışma zamanı optimizasyonları.
- ERP, stok ve satış yönetimi, kurumsal doküman arama ve diğer uygulamalarda çevrimdışı yapay zekâ özelliklerinin doğrudan kullanılabilmesi.

Bunlar gelecek sürümler için planlanan çalışmalardır. Güncel yol haritası: [ROADMAP.md](ROADMAP.md).

## Geliştiriciler için

Kaynak koddan çalıştırmak için Rust, Node.js/npm, CMake, C++ araç zinciri ve libclang gerekir. Windows CUDA derleme gereksinimleri ve paketleme adımları [RELEASE.md](RELEASE.md) dosyasındadır.

```bash
git clone https://github.com/AhmetKanyilmaz/SynaptiQ.git
cd SynaptiQ
cargo check --workspace --locked
cargo test --workspace --locked
cd apps/desktop
npm ci
npm run typecheck
npm test
npm run tauri -- dev
```

[Mimari](ARCHITECTURE.md) · [Testler](TESTING.md) · [Derleme ve dağıtım](RELEASE.md) · [Yol haritası](ROADMAP.md)

## Katkı ve lisans

Hata bildirimleri ve öneriler için [Issues](https://github.com/AhmetKanyilmaz/SynaptiQ/issues) bölümünü kullanabilirsiniz.

SynaptiQ [Apache-2.0](LICENSE) lisansı ile geliştirilmektedir. Native çıkarım bileşenlerinin bildirimleri [native-inference.txt](apps/desktop/src-tauri/licenses/native-inference.txt) dosyasında yer alır; model lisansları ayrıca geçerlidir.

**Geliştirici:** [Ahmet Emirhan Kanyılmaz](https://github.com/AhmetKanyilmaz)
