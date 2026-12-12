import logo from '../../../assets/logo.svg?raw';

export function GET() {
	return new Response(logo, { headers: { 'Content-Type': 'image/svg+xml' } });
}
