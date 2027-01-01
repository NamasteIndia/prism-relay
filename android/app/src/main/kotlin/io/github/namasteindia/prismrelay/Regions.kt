package io.github.namasteindia.prismrelay

import java.util.Locale

/** A region a copy of the Worker can run in: the list of app/src/lib/relay.ts. */
data class Region(val id: String, val country: String, val city: String = "") {
    private val countryName: String get() = Locale.Builder().setRegion(country).build().displayCountry
    val name: String get() = if (city.isEmpty()) countryName else "$city, $countryName"

    /** The flag as an emoji: two letters of a special alphabet. */
    val flag: String get() = country.map { String(Character.toChars(0x1F1E6 + (it - 'A'))) }.joinToString("")
}

object Regions {
    val all = listOf(
        Region("singapore", "SG"), Region("tokyo", "JP", "Tokyo"), Region("hong-kong", "HK"),
        Region("seoul", "KR", "Seoul"), Region("mumbai", "IN", "Mumbai"), Region("sydney", "AU", "Sydney"),
        Region("frankfurt", "DE", "Frankfurt"), Region("london", "GB", "London"), Region("us-east", "US", "Ashburn"),
        Region("us-west", "US", "San Jose"), Region("taipei", "TW", "Taipei"), Region("jakarta", "ID", "Jakarta"),
        Region("kuala-lumpur", "MY", "Kuala Lumpur"), Region("doha", "QA", "Doha"), Region("tel-aviv", "IL", "Tel Aviv"),
        Region("auckland", "NZ", "Auckland"), Region("paris", "FR", "Paris"), Region("amsterdam", "NL", "Amsterdam"),
        Region("brussels", "BE", "Brussels"), Region("dublin", "IE", "Dublin"), Region("madrid", "ES", "Madrid"),
        Region("milan", "IT", "Milan"), Region("zurich", "CH", "Zurich"), Region("warsaw", "PL", "Warsaw"),
        Region("stockholm", "SE", "Stockholm"), Region("oslo", "NO", "Oslo"), Region("helsinki", "FI", "Helsinki"),
        Region("toronto", "CA", "Toronto"), Region("mexico", "MX", "Mexico City"), Region("sao-paulo", "BR", "São Paulo"),
        Region("santiago", "CL", "Santiago"), Region("johannesburg", "ZA", "Johannesburg"),
    )

    fun find(id: String) = all.find { it.id == id }

    private fun account(url: String, name: String = "") =
        Regex("^https://$name[a-z0-9-]*\\.([a-z0-9-]+)\\.workers\\.dev(/|$)", RegexOption.IGNORE_CASE).find(url.trim())?.groupValues?.get(1)

    /** Where a region's Worker is, or would be: once one is known, the others are found by their names. */
    fun address(s: Settings, id: String): String? {
        s.regions[id]?.takeIf { it.isNotBlank() }?.let { return it }
        val account = s.regions.values.firstNotNullOfOrNull { account(it, "prism-relay-") } ?: account(s.relayUrl)
        return account?.let { "https://prism-relay-$id.$it.workers.dev/" }
    }
}
