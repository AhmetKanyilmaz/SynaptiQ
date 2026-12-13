//! Revision-pinned GGUF metadata from Hugging Face's Git LFS records.

#[derive(Clone, Copy, Debug)]
pub struct CatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub parameters: u64,
    pub repository: &'static str,
    pub base_model: &'static str,
    pub revision: &'static str,
    pub filename: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub layers: u64,
    pub context_length: u32,
}

impl CatalogEntry {
    pub const ARCHITECTURE: &str = "qwen3";
    pub const QUANTIZATION: &str = "Q4_K_M";
    pub const LICENSE: &str = "Apache-2.0";

    pub fn url(self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repository, self.revision, self.filename
        )
    }

    pub fn kv_bytes(self, context: usize) -> u64 {
        // K and V, each FP16, with eight KV heads of dimension 128.
        self.layers * 2 * 2 * 8 * 128 * context.min(self.context_length as usize) as u64
    }

    pub fn estimated_ram(self, context: usize) -> u64 {
        self.bytes + self.kv_bytes(context) + (512 << 20)
    }
}

pub const CATALOG: &[CatalogEntry] = &[
    CatalogEntry {
        id: "qwen3-0-6b",
        name: "Qwen3 0.6B",
        parameters: 600_000_000,
        repository: "bartowski/Qwen_Qwen3-0.6B-GGUF",
        base_model: "Qwen/Qwen3-0.6B",
        revision: "60b85c0e3d8fe0f6474f406922a26d12aca4550d",
        filename: "Qwen_Qwen3-0.6B-Q4_K_M.gguf",
        bytes: 484_220_320,
        sha256: "9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14",
        layers: 28,
        context_length: 32_768,
    },
    CatalogEntry {
        id: "qwen3-1-7b",
        name: "Qwen3 1.7B",
        parameters: 1_700_000_000,
        repository: "bartowski/Qwen_Qwen3-1.7B-GGUF",
        base_model: "Qwen/Qwen3-1.7B",
        revision: "dcb19155b962dbb6389f4691a982043a8e651022",
        filename: "Qwen_Qwen3-1.7B-Q4_K_M.gguf",
        bytes: 1_282_439_584,
        sha256: "72c5c3cb38fa32d5256e2fe30d03e7a64c6c79e668ad84057e3bd66e250b24fb",
        layers: 28,
        context_length: 32_768,
    },
    CatalogEntry {
        id: "qwen3-4b",
        name: "Qwen3 4B",
        parameters: 4_000_000_000,
        repository: "Qwen/Qwen3-4B-GGUF",
        base_model: "Qwen/Qwen3-4B",
        revision: "bc640142c66e1fdd12af0bd68f40445458f3869b",
        filename: "Qwen3-4B-Q4_K_M.gguf",
        bytes: 2_497_280_256,
        sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
        layers: 36,
        context_length: 40_960,
    },
    CatalogEntry {
        id: "qwen3-8b",
        name: "Qwen3 8B",
        parameters: 8_000_000_000,
        repository: "Qwen/Qwen3-8B-GGUF",
        base_model: "Qwen/Qwen3-8B",
        revision: "7c41481f57cb95916b40956ab2f0b139b296d974",
        filename: "Qwen3-8B-Q4_K_M.gguf",
        bytes: 5_027_783_488,
        sha256: "d98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785",
        layers: 36,
        context_length: 40_960,
    },
    CatalogEntry {
        id: "qwen3-14b",
        name: "Qwen3 14B",
        parameters: 14_000_000_000,
        repository: "Qwen/Qwen3-14B-GGUF",
        base_model: "Qwen/Qwen3-14B",
        revision: "530227a7d994db8eca5ab5ced2fb692b614357fd",
        filename: "Qwen3-14B-Q4_K_M.gguf",
        bytes: 9_001_752_960,
        sha256: "500a8806e85ee9c83f3ae08420295592451379b4f8cf2d0f41c15dffeb6b81f0",
        layers: 40,
        context_length: 40_960,
    },
];
