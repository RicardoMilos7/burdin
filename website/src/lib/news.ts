import { getCollection, type CollectionEntry } from 'astro:content';

export type NewsEntry = CollectionEntry<'news'>;

/** Every news post, newest first. Ties fall back to the title so builds stay deterministic. */
export async function getNews(): Promise<NewsEntry[]> {
	const entries = await getCollection('news');
	return entries.sort(
		(a, b) => b.data.date.valueOf() - a.data.date.valueOf() || a.data.title.localeCompare(b.data.title),
	);
}

/** The news post announcing a release, matched by its `version` field, slug, or title. */
export async function getNewsForVersion(version: string): Promise<NewsEntry | undefined> {
	const normalize = (value: string) => value.replace(/^v/, '');
	const slug = (value: string) => normalize(value).replaceAll('.', '');
	const target = normalize(version);
	const escaped = target.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
	const titlePattern = new RegExp(`(^|[^0-9A-Za-z])v?${escaped}(?![0-9A-Za-z])`, 'i');
	const entries = await getNews();
	return entries.find(
		(entry) =>
			(entry.data.version !== undefined && normalize(entry.data.version) === target) ||
			slug(entry.id) === slug(version) ||
			titlePattern.test(entry.data.title),
	);
}

const formatter = new Intl.DateTimeFormat('en-US', {
	year: 'numeric',
	month: 'long',
	day: 'numeric',
	timeZone: 'UTC',
});

export function formatDate(date: Date): string {
	return formatter.format(date);
}

export function isoDate(date: Date): string {
	return date.toISOString().slice(0, 10);
}
