import { getCollection, type CollectionEntry } from 'astro:content';

export type NewsEntry = CollectionEntry<'news'>;

/** Every news post, newest first. Ties fall back to the title so builds stay deterministic. */
export async function getNews(): Promise<NewsEntry[]> {
	const entries = await getCollection('news');
	return entries.sort(
		(a, b) => b.data.date.valueOf() - a.data.date.valueOf() || a.data.title.localeCompare(b.data.title),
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
